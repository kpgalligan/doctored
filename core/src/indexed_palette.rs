//! Indexed Color's palette math (#1 Indexed phase 1a, KERNEL): the
//! deterministic palettes, the forced colours, Transparency and Matte, the
//! nearest-entry map and Floyd–Steinberg error diffusion, all on 8-bit codes
//! (`designs/indexed-mode.md`). `indexed_convert` is the adapter that
//! reads a document's pixels into these functions and writes the index plane.
//!
//! * **Web** is the 216-colour cube, entry `36r + 6g + b` at level `51i`.
//! * **Uniform** is the `k`-level cube (`cube`: levels `round(255i/(k−1))`,
//!   r slowest), `k` the largest in 2..=6 whose cube, joined with the forced
//!   colours, fits the colour budget (`uniform`); the forced colours come first.
//!   Forced Custom (phase 3c) is the options' `forced_table` in order, a
//!   repeated colour dropped (`Forced::colors`).
//! * **System (Mac OS)** and **System (Windows)** are the platforms' fixed
//!   256-entry tables, typed out in `system_mac` and `system_windows`.
//! * **Exact** is the image's distinct opaque colours in first-occurrence
//!   raster order (`ExactColors`), refused past the budget.
//! * **Adaptive** (#1 phase 1b) is median cut, made deterministic: the
//!   opaque colours are counted in one 2²⁴ histogram (`ColorHistogram`,
//!   [`ADAPTIVE_BYTES`]) and the distinct ones start as one box in key
//!   order. While there are fewer boxes than the budget, the box with the
//!   largest total count × widest channel range (max − min over its
//!   colours; ties to the lowest box) splits; a box of one colour scores 0
//!   and never splits. Weighting the count by the range means a distinct
//!   colour covering a large area is cut away from its neighbours before a
//!   near-uniform background's near-duplicates split again, which a count
//!   alone would keep splitting. The chosen box is sorted on its widest
//!   channel (ties r, g, b; then by the packed key) and cut where the lower
//!   part first holds half the count, after Heckbert, "Color Image
//!   Quantization for Frame Buffer Display" (SIGGRAPH 1982); the range
//!   weighting is the modified median cut's (MMCQ) variants'. The lower part
//!   keeps the box's place and the upper is appended. Each entry is its
//!   box's count-weighted mean, rounded half up. The forced colours lead,
//!   and cut entries equal to one of them are dropped.
//!
//! The nearest entry is the least squared RGB distance, ties to the lowest
//! index, never the transparent entry, memoized per 24-bit colour in one
//! `u16` table of [`MEMO_BYTES`] (`NearestMap`). Diffusion is classic
//! Floyd–Steinberg (1976) in raster order with its error scaled by Amount
//! (`Diffusion`); no Photoshop take measured it (phase 3's). Pattern and
//! Noise are `indexed_dither`'s.
//!
//! All of it is Blood's (`blood/indexed_palette.blood`): the palettes, the collectors' rows, the cut, `prepare`, the
//! search and its memo, and the diffusion. The palettes' names, the refusals' sentences and the memory are here.

use crate::blood;
use crate::precision_image::reserved_vec;

/// One 8-bit RGB colour.
pub(crate) type Rgb = [u8; 3];

/// A pixel as Transparency and Matte leave it ([`prepare_run`]): the opaque colour to index and a nonzero byte, or a
/// transparent pixel, whose last byte is 0.
pub(crate) type Prepared = [u8; 4];

/// Whether a prepared pixel is transparent.
pub(crate) fn is_clear(pixel: &Prepared) -> bool {
    pixel[3] == 0
}

/// A palette of at most `most` entries that `fill` writes, answering through its second argument how many it holds.
fn made(most: usize, fill: impl FnOnce(&mut [Rgb], &mut usize)) -> Vec<Rgb> {
    let (mut out, mut count) = (vec![[0; 3]; most], 0);
    fill(&mut out, &mut count);
    out.truncate(count);
    out
}

/// `colors` as a list that grew by its entries past the first `given`, each pushed when it came. A document keeps its palette and counts
/// the room the list has, so the room is a list's that was filled so.
fn grown(given: usize, colors: &[Rgb]) -> Vec<Rgb> {
    let (given, pushed) = colors.split_at(given);
    let mut out = given.to_vec();
    for &rgb in pushed {
        out.push(rgb);
    }
    out
}

/// The fewest and most entries an Indexed Color palette holds.
pub(crate) const MIN_COLORS: usize = 2;
pub(crate) const MAX_COLORS: usize = 256;

/// The nearest-entry memo: one `u16` per 24-bit colour (32 MiB), charged
/// exactly by every plan that builds a [`NearestMap`].
pub(crate) const MEMO_BYTES: u64 = (1 << 24) * 2;

/// The Exact palette's seen-colour bit set: one bit per 24-bit colour (2 MiB).
pub(crate) const EXACT_BYTES: u64 = (1 << 24) / 8;

/// The memo's "not yet computed" value; a palette holds at most 256 entries.
const UNKNOWN: u16 = u16::MAX;

/// The Mode ▸ Indexed Color palettes phases 1a, 1b and 1c ship (1c's
/// Custom takes its table from the options, `indexed_act::custom`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Palette {
    Exact,
    Web,
    Uniform,
    Adaptive,
    SystemMac,
    SystemWindows,
    Custom,
}

impl Palette {
    /// The options' wire name (`indexed_convert`).
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "exact" => Palette::Exact,
            "web" => Palette::Web,
            "uniform" => Palette::Uniform,
            "adaptive" => Palette::Adaptive,
            "system_mac" => Palette::SystemMac,
            "system_windows" => Palette::SystemWindows,
            "custom" => Palette::Custom,
            _ => return None,
        })
    }

    /// Whether the palette is one of the fixed 256-entry System tables, whose
    /// entry 255 becomes the transparent index when the image needs one.
    pub(crate) fn is_system(self) -> bool {
        matches!(self, Palette::SystemMac | Palette::SystemWindows)
    }
}

/// The Forced colours (the Uniform and Adaptive palettes'). `Custom` (phase
/// 3c) is the options' `forced_table`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Forced {
    None,
    BlackWhite,
    Primaries,
    Web,
    Custom(Vec<Rgb>),
}

impl Forced {
    /// The four named sets; `custom` needs its table and is built by the
    /// caller (`indexed_convert`).
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "none" => Forced::None,
            "black_white" => Forced::BlackWhite,
            "primaries" => Forced::Primaries,
            "web" => Forced::Web,
            _ => return None,
        })
    }

    /// The forced colours, in the order they lead the palette: Black and
    /// White; the Primaries order (red, green, blue, cyan,
    /// magenta, yellow, black, white); the Web cube; Custom's entries in
    /// order, a repeated colour dropped (the first kept).
    pub(crate) fn colors(&self) -> Vec<Rgb> {
        let (set, table): (u32, &[Rgb]) = match self {
            Forced::None => (0, &[]),
            Forced::BlackWhite => (1, &[]),
            Forced::Primaries => (2, &[]),
            Forced::Web => (3, &[]),
            Forced::Custom(table) => (4, table),
        };
        made(table.len().max(WEB_COLORS), |out, count| {
            blood::indexed_forced(set, table, out, count);
        })
    }
}

/// The Web palette's entries.
const WEB_COLORS: usize = 216;

/// The 216-colour Web palette: entry `36r + 6g + b`, each level `51i`.
pub(crate) fn web() -> Vec<Rgb> {
    cube(6)
}

/// The `k`-level colour cube, `k` in 2..=6: levels `round(255i/(k−1))`,
/// entry `(r·k + g)·k + b` (r slowest). `cube(6)` is the Web palette.
pub(crate) fn cube(k: usize) -> Vec<Rgb> {
    made(WEB_COLORS, |out, count| {
        blood::indexed_cube(k, out, count);
    })
}

/// The Uniform palette (module doc): the largest `k` in 2..=6 with
/// `|forced ∪ cube_k| + t ≤ colors`, `t` 1 when a transparent entry will be
/// appended. No such `k` refuses, naming `N = |forced ∪ cube_2| + t`.
pub(crate) fn uniform(
    colors: usize,
    forced: &Forced,
    transparent: bool,
) -> Result<Vec<Rgb>, String> {
    let forced = forced.colors();
    let (mut refused, mut needed) = (false, 0);
    let palette = made(forced.len() + WEB_COLORS, |out, count| {
        refused = blood::indexed_uniform(colors, &forced, transparent, out, count) != blood::DONE;
        if refused {
            needed = std::mem::take(count);
        }
    });
    if refused {
        return Err(format!(
            "The Uniform palette needs at least {needed} colours with these options."
        ));
    }
    Ok(grown(forced.len(), &palette))
}

/// System (Mac OS): the 6-level cube FF→00, r slowest, without 000000
/// (entries 0–214); the EE, DD, BB, AA, 88, 77, 55, 44, 22 and 11 ramps of
/// red, green, blue and gray (215–254); 000000 (255).
pub(crate) fn system_mac() -> Vec<Rgb> {
    let mut out = vec![[0; 3]; MAX_COLORS];
    blood::indexed_system(true, &mut out);
    out
}

/// System (Windows): the ten low Win32 static colours (0–9), the 6-level
/// cube ascending, r slowest (10–225), black (226–245), the ten high static
/// colours (246–255).
pub(crate) fn system_windows() -> Vec<Rgb> {
    let mut out = vec![[0; 3]; MAX_COLORS];
    blood::indexed_system(false, &mut out);
    out
}

/// The Exact palette's refusal past `budget` colours.
pub(crate) fn exact_refusal(budget: usize) -> String {
    format!("The Exact palette holds at most {budget} colours; this image has more.")
}

/// The Exact palette's collector: distinct colours in first-occurrence order
/// over one bit set of [`EXACT_BYTES`].
pub(crate) struct ExactColors {
    seen: Vec<u64>,
    /// A place for each colour of the budget, the first `count` taken.
    colors: Vec<Rgb>,
    count: usize,
    over: bool,
}

impl ExactColors {
    pub(crate) fn new(budget: usize) -> Result<Self, String> {
        let words = (1usize << 24) / 64;
        let mut seen = reserved_vec(words)?;
        seen.resize(words, 0u64);
        Ok(Self {
            seen,
            colors: vec![[0; 3]; budget],
            count: 0,
            over: false,
        })
    }

    /// Records a row's opaque colours; false once the budget is exceeded.
    pub(crate) fn push_row(&mut self, row: &[Prepared]) -> bool {
        if !self.over {
            let mut within = true;
            blood::indexed_exact_row(
                row,
                &mut self.seen,
                &mut self.colors,
                &mut self.count,
                &mut within,
            );
            self.over = !within;
        }
        !self.over
    }

    /// The palette, padded by `pad_to_min`, or the refusal past `budget`
    /// (at most the budget the collector was made with). A caller that
    /// appends a transparent entry passes a budget one smaller, so the
    /// padded palette plus that entry still fits the colour count (2 colours,
    /// one opaque and one transparent, is the opaque colour and the
    /// transparent entry).
    pub(crate) fn finish(self, budget: usize) -> Result<Vec<Rgb>, String> {
        if self.over || self.count > budget {
            return Err(exact_refusal(budget));
        }
        let palette = made(self.count.max(MIN_COLORS), |out, count| {
            out[..self.count].copy_from_slice(&self.colors[..self.count]);
            blood::indexed_pad_to_min(out, self.count, budget, count);
        });
        Ok(grown(0, &palette))
    }
}

/// The Adaptive palette's histogram: one `u32` count per 24-bit colour
/// (64 MiB), charged exactly by the plan.
pub(crate) const ADAPTIVE_BYTES: u64 = (1 << 24) * 4;

/// What one distinct colour costs the median cut: its key and its count.
pub(crate) const ADAPTIVE_COLOR_BYTES: u64 = 8;

/// The Adaptive palette's colour counts (module doc), over [`ADAPTIVE_BYTES`].
pub(crate) struct ColorHistogram {
    counts: Vec<u32>,
}

impl ColorHistogram {
    pub(crate) fn new() -> Result<Self, String> {
        let mut counts = reserved_vec(1 << 24)?;
        counts.resize(1 << 24, 0u32);
        Ok(Self { counts })
    }

    /// Counts a row's opaque colours.
    pub(crate) fn push_row(&mut self, row: &[Prepared]) {
        blood::indexed_count_row(row, &mut self.counts);
    }
}

/// Median cut after Heckbert (1982), deterministically (module doc): at
/// most `entries` colours, one a box. An empty histogram answers none.
pub(crate) fn median_cut(histogram: &ColorHistogram, entries: usize) -> Result<Vec<Rgb>, String> {
    let mut distinct = 0;
    blood::indexed_distinct(&histogram.counts, &mut distinct);
    let mut colors: Vec<[u32; 2]> = reserved_vec(distinct)?;
    colors.resize(distinct, [0; 2]);
    Ok(made(entries.min(distinct), |out, count| {
        blood::indexed_median_cut(&histogram.counts, &mut colors, entries, out, count);
    }))
}

/// The colours the median cut may make under these options, or the
/// refusal naming `N = |forced| + t + 1`.
pub(crate) fn adaptive_budget(
    colors: usize,
    forced: &Forced,
    transparent: bool,
) -> Result<usize, String> {
    let needed = forced.colors().len() + usize::from(transparent);
    colors
        .checked_sub(needed)
        .filter(|budget| *budget >= 1)
        .ok_or_else(|| {
            format!(
                "The Adaptive palette needs at least {} colours with these options.",
                needed + 1
            )
        })
}

/// The Adaptive palette (module doc): the forced colours, then the median
/// cut of `colors − |forced| − t` entries without those equal to a forced
/// colour, padded by `pad_to_min`.
pub(crate) fn adaptive(
    histogram: &ColorHistogram,
    colors: usize,
    forced: &Forced,
    transparent: bool,
) -> Result<Vec<Rgb>, String> {
    let budget = adaptive_budget(colors, forced, transparent)?;
    let forced = forced.colors();
    let cut = median_cut(histogram, budget)?;
    let most = colors - usize::from(transparent);
    let palette = made(forced.len() + cut.len().max(MIN_COLORS), |out, count| {
        blood::indexed_adaptive(&forced, &cut, most, out, count);
    });
    Ok(grown(forced.len(), &palette))
}

/// A u16 sample's 8-bit code, `(v + 128) / 257`.
pub(crate) fn code8(v: u16) -> u8 {
    crate::precision_quantize::nearest(v)
}

/// [`code8`] of each of a run's samples.
pub(crate) fn codes8(run: &[[u16; 4]], out: &mut [[u8; 4]]) {
    blood::indexed_codes8(run, out);
}

/// A run of straight-alpha pixels at their 8-bit codes under Transparency and Matte. With Transparency and
/// no matte, alpha below 128 is transparent and the rest keeps its colour
/// unmatted; with a matte, alpha 0 is transparent and the rest is composited
/// over the matte. Without Transparency every pixel is composited over the
/// matte (white when none).
pub(crate) fn prepare_run(
    run: &[[u16; 4]],
    transparency: bool,
    matte: Option<Rgb>,
    out: &mut [Prepared],
) {
    let matte = matte.as_ref().map_or(&[][..], |rgb| rgb);
    blood::indexed_prepare(run, transparency, matte, out);
}

/// The nearest-entry map of one palette (module doc), memoized over
/// [`MEMO_BYTES`].
pub(crate) struct NearestMap {
    pub(crate) palette: Vec<Rgb>,
    transparent: Option<usize>,
    pub(crate) memo: Vec<u16>,
}

impl NearestMap {
    /// `transparent` is never matched. The palette holds 2..=256 entries and
    /// at least one opaque one.
    pub(crate) fn new(palette: Vec<Rgb>, transparent: Option<usize>) -> Result<Self, String> {
        if !(MIN_COLORS..=MAX_COLORS).contains(&palette.len()) {
            return Err("an Indexed Color palette holds 2 to 256 colours".into());
        }
        let mut memo = reserved_vec(1 << 24)?;
        memo.resize(1 << 24, UNKNOWN);
        Ok(Self {
            palette,
            transparent,
            memo,
        })
    }

    /// The transparent index as Blood takes it.
    pub(crate) fn transparent(&self) -> i64 {
        entry_code(self.transparent)
    }

    /// The nearest opaque entry: least squared RGB distance, ties to the
    /// lowest index.
    pub(crate) fn index(&mut self, rgb: Rgb) -> u8 {
        let mut out = 0;
        let transparent = self.transparent();
        blood::indexed_index(&self.palette, transparent, &mut self.memo, &rgb, &mut out);
        out
    }
}

/// An optional entry as Blood takes it: −1 for none.
fn entry_code(index: Option<usize>) -> i64 {
    index.map_or(-1, |i| i as i64)
}

/// The nearest opaque entry of `palette` to `rgb` with no memo: least
/// squared RGB distance, ties to the lowest index, never `transparent`. The
/// one search [`NearestMap::index`] memoizes; a single lookup (the clear
/// pixel's background entry, `indexed_edge::clear_index`) calls it direct,
/// so it builds no [`MEMO_BYTES`] table.
pub(crate) fn nearest_entry(palette: &[Rgb], transparent: Option<usize>, rgb: Rgb) -> u8 {
    let mut out = 0;
    blood::indexed_nearest_entry(palette, entry_code(transparent), &rgb, &mut out);
    out
}

/// Dither None: each opaque pixel's nearest entry, each transparent pixel
/// `transparent`.
pub(crate) fn plain_row(
    map: &mut NearestMap,
    source: &[Prepared],
    transparent: u8,
    out: &mut [u8],
) {
    let index = map.transparent();
    blood::indexed_plain_row(&map.palette, index, &mut map.memo, source, transparent, out);
}

/// Floyd–Steinberg diffusion over one image, fed row by row (module doc).
pub(crate) struct Diffusion {
    amount: f64,
    preserve_exact: bool,
    current: Vec<[f64; 3]>,
    next: Vec<[f64; 3]>,
}

impl Diffusion {
    /// The error rows' bytes for an image `width` wide.
    pub(crate) fn scratch_bytes(width: u32) -> u64 {
        2 * u64::from(width) * 24
    }

    /// `amount` in 1..=100 percent.
    pub(crate) fn new(width: u32, amount: u32, preserve_exact: bool) -> Result<Self, String> {
        let width = width as usize;
        let mut current = reserved_vec(width)?;
        current.resize(width, [0.0; 3]);
        let mut next = reserved_vec(width)?;
        next.resize(width, [0.0; 3]);
        Ok(Self {
            amount: f64::from(amount.clamp(1, 100)),
            preserve_exact,
            current,
            next,
        })
    }

    /// The error the next row starts from, for its test.
    pub(crate) fn carried(&self) -> &[[f64; 3]] {
        &self.current
    }

    /// One row, left to right: `w = clamp(src + e, 0, 255)`, the entry
    /// nearest `round(w)`, and `(w − entry)·amount/100` spread 7/16 right,
    /// 3/16 below-left, 5/16 below, 1/16 below-right, dropped past the
    /// edges. A transparent pixel takes and emits none; under Preserve Exact
    /// a source colour equal to an entry takes that entry and emits none.
    pub(crate) fn row(
        &mut self,
        map: &mut NearestMap,
        source: &[Prepared],
        transparent: u8,
        out: &mut [u8],
    ) {
        let index = map.transparent();
        blood::indexed_diffuse_row(
            &map.palette,
            index,
            &mut map.memo,
            self.amount,
            self.preserve_exact,
            source,
            transparent,
            &mut self.current,
            &mut self.next,
            out,
        );
        // The row leaves `current` at zero, the new row below's start.
        std::mem::swap(&mut self.current, &mut self.next);
    }
}
