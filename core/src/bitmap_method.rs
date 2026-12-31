//! Bitmap mode's 1-bit math (#1 Bitmap phases 1a and 1b, KERNEL): the
//! five methods that turn an 8-bit gray row into black and white, the
//! packed plane's layout and Grayscale's Size Ratio block average
//! (`designs/bitmap-mode.md`). `bitmap_convert` is the adapter that
//! reads a document's pixels into these functions and builds the document.
//! Phase 2b's Photoshop take (`scripts/photoshop-probe/bitmap_take.py`,
//! take1 on a confirm scene, every gate declared before it) CONFIRMED 50%
//! Threshold at 128, PASSED the Pattern Dither table fitted from phase 1b's
//! smoke (99.20 % of take1's pixels), and found Photoshop's Diffusion Dither
//! in no error-diffusion kernel tried: it varies between sessions, so the
//! shipped [`DIFFUSION`] is the fitted kernel that agreed most (69.9 %),
//! disclosed as not matching. Halftone Screen ships its declared default.
//! A gray `g` is an 8-bit code and a bit 1 is white.
//!
//! * **The plane** is packed: `ceil(width / 8)` bytes a row ([`stride`]),
//!   the leftmost pixel in the most significant bit, 1 white and 0 black,
//!   the pad bits past the width 0 ([`pack_row`], [`is_white`]).
//! * **50% Threshold** makes a pixel white iff `g ≥ THRESHOLD_WHITE`
//!   (128, the middle gray level); take1 agreed on every pixel.
//! * **Pattern Dither** reads the 8 × 8 threshold table
//!   `PATTERN_THRESHOLDS` at `T[y mod 8][x mod 8]` from the canvas origin:
//!   white iff `g ≥ T`. The table is the take's PT8-MID: at each position the
//!   midpoint, rounded down, of the gray interval phase 1b's smoke left
//!   between its darkest white and its lightest black. It is not Bayer's
//!   order; `bayer` stays for `indexed_dither`.
//! * **Diffusion Dither** is the error diffusion [`DIFFUSION`] declares
//!   ([`DiffusionRule`]: Sierra Lite's three taps `2/4` ahead, `1/4` below
//!   behind and `1/4` below, serpentine, unclamped, white iff `w ≥ 128`),
//!   the take's best kernel, disclosed as not matching Photoshop's (69.9 %;
//!   Photoshop's differs between sessions). Floyd–Steinberg's master copy is
//!   `indexed_palette::Diffusion`; this is a different kernel and scan, not a
//!   second copy of it.
//! * **Halftone Screen** ([`Screen`], under the [`HALFTONE`] rule): pixel
//!   (x, y) sits at `X = (x+½)/ppi.x`, `Y = (y+½)/ppi.y` inches, y down; with
//!   `φ = turn·angle·π/180`, the screen coordinates are `u = f(X cos φ +
//!   Y sin φ)` and `v = f(−X sin φ + Y cos φ)` (each `+½` when `centred`),
//!   and the cell coordinates `s = 2·frac(u) − 1`, `t = 2·frac(v) − 1`. The
//!   pixel is white iff `g > 0.5 + 254·F`. Under AREA, `F` is the fraction
//!   of a [`SPOT_SAMPLES`]² grid of cell points whose spot value is below
//!   the pixel's (the spot function read as an order, as PostScript
//!   halftones read it); under VALUE, the spot value scaled from its
//!   range to 0…1. A high spot value is a high threshold, so
//!   a light gray leaves a small black dot where the spot peaks.
//! * **Custom Pattern** tiles a pattern's gray ([`ThresholdTile`]) from the
//!   canvas origin as the threshold: white iff `g > gray[y mod h][x mod w]`
//!   (unmeasured, Photoshop's presets being its own).
//! * **Size Ratio** (Bitmap → Grayscale) averages each `ratio × ratio`
//!   block, the partial blocks at the right and bottom edges over their
//!   pixels inside the canvas only: `(510·W + n) / (2n)`, which is `255·W/n`
//!   rounded half up in integers (W whites, n pixels).
//!
//! The methods' rows, the packing, the average and `white_over` are Blood's (`blood/bitmap_method.blood`), as are
//! Threshold's level and Pattern's table; the names, the shipped rules, the sizes and the memory are here.

use std::sync::Arc;

use crate::blood;

/// One place an error diffusion sends a pixel's error to ([`DiffusionRule`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct ErrorTap {
    dx: i32,
    dy: u32,
    weight: u32,
}

impl ErrorTap {
    pub(crate) const fn to(dx: i32, dy: u32, weight: u32) -> Self {
        Self { dx, dy, weight }
    }
}

/// [`DiffusionRule`] without its taps.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct DiffusionRecord {
    white_at: f64,
    divisor: u32,
    serpentine: u32,
    clamp: u32,
    rows: u32,
}

/// An error diffusion's declared rule (module doc): each pixel's `w = g +`
/// its carried error (clamped to 0…255 when `clamp`) is white iff `w ≥
/// white_at`; its error `w − {0, 255}` goes to each tap `(dx, dy, weight)`
/// as `e·weight/divisor`, `dx` pixels ahead along the scan and `dy` rows
/// below, dropped past the edges. `serpentine` walks odd rows right to left
/// with the taps mirrored. Every product and sum is f64 in that order, so
/// `bitmap_take.py`'s `diffuse` reproduces it bit for bit. Floyd–Steinberg
/// is `indexed_palette::Diffusion`'s (the master copy, Indexed Color's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DiffusionRule {
    pub(crate) divisor: u32,
    pub(crate) taps: &'static [ErrorTap],
    pub(crate) serpentine: bool,
    pub(crate) clamp: bool,
    pub(crate) white_at: f64,
}

impl DiffusionRule {
    /// The error rows the rule keeps: the current row and every row a tap
    /// reaches below it.
    fn rows(&self) -> usize {
        self.taps
            .iter()
            .map(|tap| tap.dy as usize)
            .max()
            .unwrap_or(0)
            + 1
    }

    /// The rule as Blood takes it, its taps beside it.
    fn record(&self) -> DiffusionRecord {
        DiffusionRecord {
            white_at: self.white_at,
            divisor: self.divisor,
            serpentine: self.serpentine.into(),
            clamp: self.clamp.into(),
            rows: self.rows() as u32,
        }
    }

    /// The error rows' bytes for rows `width` wide (one f64 a pixel a row).
    pub(crate) fn scratch_bytes(&self, width: u32) -> u64 {
        self.rows() as u64 * u64::from(width) * 8
    }
}

/// Diffusion Dither's shipped rule (module doc): phase 2b's MISS-FITTED
/// kernel, LITE-SERP-FREE-128 (Sierra Lite, serpentine, unclamped, white at
/// 128), which agreed with take1's Photoshop bits on 11460 of 16384 pixels
/// (69.9 %) against Floyd–Steinberg's 11250. Photoshop's own diffusion is
/// in no kernel tried and changes between sessions, so this is disclosed as
/// not matching it.
pub(crate) const DIFFUSION: DiffusionRule = DiffusionRule {
    divisor: 4,
    taps: &[
        ErrorTap::to(1, 0, 2),
        ErrorTap::to(-1, 1, 1),
        ErrorTap::to(0, 1, 1),
    ],
    serpentine: true,
    clamp: false,
    white_at: 128.0,
};

/// The one rule that puts an edited pixel back on the plane (#1 Bitmap phase 2a-i, `bitmap_edit`;
/// `blood/bitmap_method.blood` says why it is this one): `gray` at `alpha` over white when
/// `background_white`, else over black, read by 50% Threshold's boundary.
pub(crate) fn white_over(gray: u8, alpha: u8, background_white: bool) -> bool {
    let mut out = 0;
    blood::bitmap_white_code(gray, alpha, background_white, &mut out);
    out != 0
}

/// [`white_over`] of a row of stored gray pixels at their 8-bit codes: one byte each into `bits`.
pub(crate) fn white_over_row(pixels: &[[u16; 4]], background_white: bool, bits: &mut [u8]) {
    blood::bitmap_white_over(pixels, background_white, bits);
}

/// Halftone Screen's shipped rule (module doc): AREA order, the screen
/// turned counterclockwise on screen by the angle, cells at the corner.
pub(crate) const HALFTONE: HalftoneRule = HalftoneRule {
    area: true,
    turn: -1.0,
    centred: false,
};

/// The AREA order's grid side: 256 × 256 cell points, sorted once a
/// conversion (512 KiB of f64).
pub(crate) const SPOT_SAMPLES: u32 = 256;

/// Halftone Screen's frequency range in lines per inch.
pub(crate) const MIN_FREQUENCY: f64 = 1.0;
pub(crate) const MAX_FREQUENCY: f64 = 999.999;

/// The largest Size Ratio Bitmap → Grayscale takes.
pub(crate) const MAX_SIZE_RATIO: u32 = 16;

/// How a halftone cell's spot becomes a threshold (module doc): `area`
/// (AREA order, else VALUE), `turn` (−1 counterclockwise on screen, +1
/// clockwise) and `centred` (cells offset by half a cell).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HalftoneRule {
    pub(crate) area: bool,
    pub(crate) turn: f64,
    pub(crate) centred: bool,
}

/// Halftone Screen's six shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpotShape {
    Round,
    Ellipse,
    Line,
    Square,
    Cross,
    Diamond,
}

impl SpotShape {
    /// The shape of an option name (`round`, `ellipse`, `line`, `square`,
    /// `cross`, `diamond`).
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "round" => SpotShape::Round,
            "ellipse" => SpotShape::Ellipse,
            "line" => SpotShape::Line,
            "square" => SpotShape::Square,
            "cross" => SpotShape::Cross,
            "diamond" => SpotShape::Diamond,
            _ => return None,
        })
    }
}

/// One Halftone Screen: `frequency` lines per inch, `angle` degrees, the
/// spot `shape` and the output resolution `ppi` (x, y) it is sampled at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Screen {
    pub(crate) frequency: f64,
    pub(crate) angle: f64,
    pub(crate) shape: SpotShape,
    pub(crate) ppi: (f64, f64),
}

impl Screen {
    /// The screen under `rule`, as Blood takes it.
    pub(crate) fn record(&self, rule: &HalftoneRule) -> ScreenRecord {
        ScreenRecord {
            frequency: self.frequency,
            angle: self.angle,
            ppi: [self.ppi.0, self.ppi.1],
            turn: rule.turn,
            shape: self.shape as u32,
            area: rule.area.into(),
            centred: rule.centred.into(),
            unused: 0,
        }
    }
}

/// [`Screen`] and [`HalftoneRule`] in one record.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct ScreenRecord {
    frequency: f64,
    angle: f64,
    ppi: [f64; 2],
    turn: f64,
    shape: u32,
    area: u32,
    centred: u32,
    unused: u32,
}

/// Custom Pattern's threshold map: one 8-bit gray a texel, row-major.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ThresholdTile {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) gray: Arc<[u8]>,
}

/// The five Bitmap methods.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Method {
    Threshold,
    Pattern,
    Diffusion,
    Halftone(Screen),
    Custom(ThresholdTile),
}

impl Method {
    /// The method's own scratch for a row `width` wide: Diffusion's error
    /// rows ([`DiffusionRule::scratch_bytes`]); Halftone's sorted spot grid;
    /// Custom's tile; Threshold and Pattern none.
    pub(crate) fn scratch_bytes(&self, width: u32) -> u64 {
        match self {
            Method::Threshold | Method::Pattern => 0,
            Method::Diffusion => DIFFUSION.scratch_bytes(width),
            Method::Halftone(_) => u64::from(SPOT_SAMPLES * SPOT_SAMPLES) * 8,
            Method::Custom(tile) => u64::from(tile.width) * u64::from(tile.height),
        }
    }
}

/// One method over an image fed row by row, top to bottom.
pub(crate) struct Binarizer {
    method: Method,
    /// Diffusion's error rows ([`DiffusionRule::rows`] of them, the current
    /// row first), one after another.
    errors: Vec<f64>,
    /// Values an error row holds.
    line: usize,
    /// Halftone's AREA order: every grid point's spot value, ascending.
    spots: Vec<f64>,
}

impl Binarizer {
    /// A binarizer for rows `width` wide; Diffusion allocates its error
    /// rows and Halftone sorts its spot grid.
    pub(crate) fn new(method: Method, width: u32) -> Result<Self, String> {
        let errors = match method {
            Method::Diffusion => error_rows(DIFFUSION.rows(), width as usize)?,
            _ => Vec::new(),
        };
        let spots = match &method {
            Method::Halftone(screen) if HALFTONE.area => spot_order(screen.shape)?,
            _ => Vec::new(),
        };
        Ok(Self {
            method,
            errors,
            line: width as usize,
            spots,
        })
    }

    /// Row `y` of 8-bit grays into `out`, one byte a pixel: 1 white, 0
    /// black.
    pub(crate) fn row(&mut self, y: u32, gray: &[u8], out: &mut [u8]) {
        match &self.method {
            Method::Diffusion => {
                diffuse_row(&DIFFUSION, &mut self.errors, self.line, y, gray, out);
            }
            Method::Pattern => {
                blood::bitmap_pattern_row(y, gray, out);
            }
            Method::Halftone(screen) => {
                blood::bitmap_halftone_row(&[screen.record(&HALFTONE)], &self.spots, y, gray, out);
            }
            Method::Custom(tile) => {
                blood::bitmap_custom_row(&tile.gray, &[tile.width, tile.height], y, gray, out);
            }
            Method::Threshold => {
                blood::bitmap_threshold_row(gray, out);
            }
        }
    }
}

/// `rows` zeroed error rows `width` wide, allocated without aborting.
pub(crate) fn error_rows(rows: usize, width: usize) -> Result<Vec<f64>, String> {
    let refused = || "could not allocate the diffusion error rows".to_string();
    let count = rows.checked_mul(width).ok_or_else(refused)?;
    let mut out = Vec::new();
    out.try_reserve_exact(count).map_err(|_| refused())?;
    out.resize(count, 0.0);
    Ok(out)
}

/// Row `y` of `rule` (module doc, [`DiffusionRule`]) into `out`: `errors` holds the rule's rows of
/// `line` values, the first this row's carried error; after
/// the row they move up one and the last starts at zero. Rows are fed from
/// `y` 0, so a serpentine rule walks odd `y` right to left.
pub(crate) fn diffuse_row(
    rule: &DiffusionRule,
    errors: &mut [f64],
    line: usize,
    y: u32,
    gray: &[u8],
    out: &mut [u8],
) {
    blood::bitmap_diffuse_row(&[rule.record()], rule.taps, errors, line, y, gray, out);
}

/// The AREA order of `shape`: its spot value at every point
/// `S_k = (k + ½)/128 − 1` of the [`SPOT_SAMPLES`]² grid, ascending.
pub(crate) fn spot_order(shape: SpotShape) -> Result<Vec<f64>, String> {
    let n = SPOT_SAMPLES as usize;
    let mut spots = Vec::new();
    spots
        .try_reserve_exact(n * n)
        .map_err(|_| "could not allocate the halftone spot order".to_string())?;
    spots.resize(n * n, 0.0);
    blood::bitmap_spot_order(shape as u32, n, &mut spots);
    Ok(spots)
}

/// Custom Pattern's threshold map of a straight RGBA8 tile (`bitmap_convert`): each texel over white, its
/// Rec. 709 luma as an 8-bit code.
pub(crate) fn threshold_tile(rgba: &[u8]) -> Vec<u8> {
    let mut gray = vec![0; rgba.len() / 4];
    blood::bitmap_threshold_tile(rgba, &mut gray);
    gray
}

/// The packed plane's bytes a row: `ceil(width / 8)`.
pub(crate) fn stride(width: u32) -> usize {
    (width as usize).div_ceil(8)
}

/// Packs `bits` (one byte a pixel, nonzero white) into `out`, MSB first,
/// the pad bits 0.
pub(crate) fn pack_row(bits: &[u8], out: &mut [u8]) {
    blood::bitmap_pack_row(bits, out);
}

/// Whether pixel `x` of a packed row is white.
pub(crate) fn is_white(packed_row: &[u8], x: usize) -> bool {
    let mut out = false;
    blood::bitmap_is_white(packed_row, x, &mut out);
    out
}

/// [`is_white`] of a packed row's pixels from its first, one byte each into `bits`: 1 white.
pub(crate) fn unpack_row(packed_row: &[u8], bits: &mut [u8]) {
    blood::bitmap_unpack_row(packed_row, bits);
}

/// The Grayscale canvas of a `width × height` plane at `ratio`:
/// `(ceil(width / ratio), ceil(height / ratio))`.
pub(crate) fn ratio_dimensions(width: u32, height: u32, ratio: u32) -> (u32, u32) {
    let ratio = ratio.max(1);
    (width.div_ceil(ratio), height.div_ceil(ratio))
}

/// Output row `out_y` of the Size Ratio average (module doc) of a packed
/// `width × height` plane: one 8-bit gray an output pixel into `out`.
pub(crate) fn block_average_row(
    packed: &[u8],
    width: u32,
    height: u32,
    ratio: u32,
    out_y: u32,
    out: &mut [u8],
) {
    let line = stride(width);
    blood::bitmap_block_average_row(packed, line, &[width, height], ratio, out_y, out);
}
