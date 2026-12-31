//! The Rust kernel `blood/sky_harmonize.blood` replaced, kept as its oracle: the core's own code as it stood, from the
//! refined mask on.

use crate::blend_oracle::{b_multiply, b_screen, LUMA_B, LUMA_G, LUMA_R};
use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::JobContext;
use crate::sampling_develop_filter_oracle::DevelopFilter;
use crate::sampling_radial_oracle::sample_exact;
use crate::sky_decontaminate_oracle::Decontamination;

/// The kernel's sentence for a picture with no sky weight; the adapters name
/// the layer (`doc_sky_replace`).
pub const NO_SKY: &str = "sky replacement found no sky";

/// How much of the sky's chroma change a full Color Adjustment carries into
/// the foreground. Half, because the foreground is lit by the sky but also by
/// the sun and by bounce light the sky does not change: a full transfer
/// paints a sunset's orange onto a white wall as strongly as onto the clouds,
/// which reads as a colour filter rather than as light. At 0.5 a 100 setting
/// moves a neutral foreground half way to the sky's cast and leaves its own
/// colours legible.
pub const COLOR_TRANSFER: f32 = 0.5;

/// Multiply or Screen: the Lighting Mode of the foreground's lighting pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingMode {
    Multiply,
    Screen,
}

/// The parsed parameters the pixels are made with.
#[derive(Clone, Copy, Debug)]
pub struct SkyParams {
    pub shift_edge: f32,
    pub fade_edge: f32,
    pub brightness: f32,
    pub temperature: f32,
    pub scale: f32,
    pub flip: bool,
    pub offset: [f32; 2],
    pub lighting_mode: LightingMode,
    pub lighting: f32,
    pub color_adjustment: f32,
    pub edge_lighting: f32,
    pub decontaminate: bool,
}

/// `(shift, fade, edge light)` radii in pixels of the `dimensions` grid
/// (module doc, steps 1 and 2): `R = clamp(Lc/64, 2, 64)·L/Lc` and `R_e =
/// clamp(Lc/32, 2, 64)·L/Lc` with `Lc` the coverage's long side and `L` the
/// grid's. The doc ops pass the canvas and the coverage's own size, so a
/// reduced document gets the commit's widths. Each radius is held within
/// refine's ±64 so a grid LARGER than its coverage (never the case in the
/// app) cannot ask for a refused width.
pub fn edge_radii(dimensions: (u32, u32), coverage: (u32, u32), p: &SkyParams) -> (f32, f32, f32) {
    let lc = coverage.0.max(coverage.1).max(1) as f32;
    let l = dimensions.0.max(dimensions.1) as f32;
    let scale = l / lc;
    let r = (lc / 64.0).clamp(2.0, 64.0) * scale;
    let re = (lc / 32.0).clamp(2.0, 64.0) * scale;
    (
        (p.shift_edge / 100.0 * r).clamp(-64.0, 64.0),
        (p.fade_edge / 100.0 * r).min(64.0),
        re.min(64.0),
    )
}

/// The coverage `coverage` (`grid` sized) read at each pixel centre of a
/// `dimensions` picture with `sampling_radial::sample_exact`'s bilinear
/// tent, as u16 codes; the codes themselves when the sizes match.
pub fn coverage_at(
    coverage: &[u16],
    grid: (u32, u32),
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    if grid == dimensions {
        return Ok(coverage.to_vec());
    }
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let (gw, gh) = (grid.0 as usize, grid.1 as usize);
    let read = |i: usize| {
        let c = f32::from(coverage[i]) / 65535.0;
        [c, c, c, 1.0]
    };
    let (sx, sy) = (gw as f64 / w as f64, gh as f64 / h as f64);
    let mut out = Vec::new();
    out.try_reserve_exact(w * h)
        .map_err(|_| "could not allocate the sky coverage".to_string())?;
    for y in 0..h {
        for x in 0..w {
            job.every(y * w + x)?;
            let q = ((x as f64 + 0.5) * sx, (y as f64 + 0.5) * sy);
            let v = sample_exact(&read, (gw, gh), q, true)[0];
            out.push((v * 65535.0).round().clamp(0.0, 65535.0) as u16);
        }
    }
    Ok(out)
}

/// The sky as straight f32 RGB in 0…1 with alpha 1, Brightness and
/// Temperature applied by Develop Filter's own stages (module doc, step
/// 3); the plain conversion when both are 0.
pub fn adjusted_sky(
    rgba8: &[u8],
    dims: (u32, u32),
    p: &SkyParams,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let n = dims.0 as usize * dims.1 as usize;
    if rgba8.len() != n * 4 {
        return Err("sky replacement sky has the wrong length".into());
    }
    let read = |i: usize| {
        let at = i * 4;
        [
            f32::from(rgba8[at]) / 255.0,
            f32::from(rgba8[at + 1]) / 255.0,
            f32::from(rgba8[at + 2]) / 255.0,
            1.0,
        ]
    };
    if p.brightness == 0.0 && p.temperature == 0.0 {
        let mut out = Vec::new();
        out.try_reserve_exact(n)
            .map_err(|_| "could not allocate the sky".to_string())?;
        for i in 0..n {
            job.every(i)?;
            out.push(read(i));
        }
        return Ok(out);
    }
    let raw = DevelopFilter {
        temperature: f64::from(p.temperature),
        tint: 0.0,
        exposure: f64::from(p.brightness) / 50.0,
        contrast: 0.0,
        highlights: 0.0,
        shadows: 0.0,
        whites: 0.0,
        blacks: 0.0,
        texture: 0.0,
        clarity: 0.0,
        dehaze: 0.0,
        vibrance: 0.0,
        saturation: 0.0,
    };
    raw.plane_in(read, dims, &SampleRange::Unit, job)
}

/// The offset a `sky_dims` sky is placed at over a `dimensions` canvas at
/// `scale` percent (module doc, step 4): `x` within `±r`, `r = min(1,
/// |sw·s − W|/(2W))` with `s = max(W/sw, H/sh)·scale/100`, and `y` within
/// `−1…0`. `r` is the travel that keeps the sky's sides outside the canvas's
/// when the sky is wider, and inside them when Scale leaves it narrower, so a
/// sideways move never uncovers a column the edge clamp would fill. A
/// negative `y` uncovers rows only below the sky's bottom, under the horizon,
/// where the clamped read stays. The one copy: the doc ops place at it, and
/// the app clamps the sheet's drag and MCP's offset through
/// `dr_sky_clamp_offset`. Callers pass non-zero sizes and a positive scale.
pub fn clamp_offset(
    dimensions: (u32, u32),
    sky_dims: (u32, u32),
    scale: f64,
    offset: [f64; 2],
) -> [f64; 2] {
    let (w, h) = (f64::from(dimensions.0), f64::from(dimensions.1));
    let (sw, sh) = (f64::from(sky_dims.0), f64::from(sky_dims.1));
    let s = (w / sw).max(h / sh) * scale / 100.0;
    let r = ((sw * s - w).abs() / (2.0 * w)).min(1.0);
    [offset[0].clamp(-r, r), offset[1].clamp(-1.0, 0.0)]
}

/// The adjusted sky placed over a `dimensions` canvas (module doc, step 4).
pub struct SkyPlacement {
    pub sky: Vec<[f32; 4]>,
    pub sky_dims: (u32, u32),
    /// Canvas pixels per sky pixel.
    pub s: f64,
    /// The canvas point the sky's top centre lands on.
    pub origin: (f64, f64),
    flip: bool,
}

impl SkyPlacement {
    pub fn new(
        sky: Vec<[f32; 4]>,
        sky_dims: (u32, u32),
        dimensions: (u32, u32),
        p: &SkyParams,
    ) -> Self {
        let (w, h) = (f64::from(dimensions.0), f64::from(dimensions.1));
        let (sw, sh) = (f64::from(sky_dims.0), f64::from(sky_dims.1));
        let scale = f64::from(p.scale);
        let s = (w / sw).max(h / sh) * scale / 100.0;
        let offset = clamp_offset(dimensions, sky_dims, scale, p.offset.map(f64::from));
        let origin = (w / 2.0 + offset[0] * w, offset[1] * h);
        Self {
            sky,
            sky_dims,
            s,
            origin,
            flip: p.flip,
        }
    }

    /// The sky's RGB at canvas pixel `(x, y)`: the bilinear read at the sky
    /// position of the pixel centre, edges clamped. `sample_exact` takes
    /// continuous positions with pixel centres at half-integers, which is the
    /// space `u` and `v` are in.
    pub fn sample(&self, x: u32, y: u32) -> [f32; 3] {
        let (sw, sh) = (f64::from(self.sky_dims.0), f64::from(self.sky_dims.1));
        let mut u = (f64::from(x) + 0.5 - self.origin.0) / self.s + sw / 2.0;
        let v = (f64::from(y) + 0.5 - self.origin.1) / self.s;
        if self.flip {
            u = sw - u;
        }
        let read = |i: usize| self.sky[i];
        let k = sample_exact(&read, (sw as usize, sh as usize), (u, v), true);
        [k[0] as f32, k[1] as f32, k[2] as f32]
    }
}

/// The scene statistics the foreground is harmonized with (module doc, step
/// 5): the placed sky's weighted mean `K̄` and the raw chroma change `d`.
#[derive(Clone, Copy, Debug)]
pub struct Harmony {
    pub sky_mean: [f32; 3],
    pub cast_shift: [f32; 3],
}

fn luma(c: [f64; 3]) -> f64 {
    f64::from(LUMA_R) * c[0] + f64::from(LUMA_G) * c[1] + f64::from(LUMA_B) * c[2]
}

/// `K̄`, `Ō` and `d` over the picture with weights `m·a`; `Err(NO_SKY)` when
/// every weight is 0.
pub fn harmony(
    read: impl Fn(usize) -> [f32; 4],
    coverage: &[u16],
    placement: &SkyPlacement,
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<Harmony, String> {
    let w = dimensions.0 as usize;
    let (mut total, mut sky, mut old) = (0.0f64, [0.0f64; 3], [0.0f64; 3]);
    for (i, &c) in coverage.iter().enumerate() {
        job.every(i)?;
        if c == 0 {
            continue;
        }
        let f = read(i);
        let weight = f64::from(c) / 65535.0 * f64::from(f[3]);
        if weight <= 0.0 {
            continue;
        }
        let k = placement.sample((i % w) as u32, (i / w) as u32);
        total += weight;
        for ch in 0..3 {
            sky[ch] += weight * f64::from(k[ch]);
            old[ch] += weight * f64::from(f[ch]);
        }
    }
    if total <= 0.0 {
        return Err(NO_SKY.into());
    }
    let sky = sky.map(|v| v / total);
    let old = old.map(|v| v / total);
    let (ys, yo) = (luma(sky), luma(old));
    Ok(Harmony {
        sky_mean: sky.map(|v| v as f32),
        cast_shift: std::array::from_fn(|ch| ((sky[ch] - ys) - (old[ch] - yo)) as f32),
    })
}

/// One output pixel (module doc, steps 6 and 7): foreground `fg` (straight,
/// alpha `fg[3]`), placed sky `sky`, refined mask `m` and edge band `band`,
/// both in 0…1.
pub fn pixel(
    fg: [f32; 4],
    sky: [f32; 3],
    m: f32,
    band: f32,
    h: &Harmony,
    p: &SkyParams,
) -> [f32; 4] {
    let a = fg[3];
    let o = m + (1.0 - m) * a;
    if o <= 0.0 {
        return [0.0; 4];
    }
    let blend: fn(f32, f32) -> f32 = match p.lighting_mode {
        LightingMode::Multiply => b_multiply,
        LightingMode::Screen => b_screen,
    };
    let color = crate::opacity_byte_oracle::quantized(p.color_adjustment / 100.0) * COLOR_TRANSFER;
    let lighting = crate::opacity_byte_oracle::quantized(p.lighting / 100.0);
    let edge = p.edge_lighting / 100.0 * band;
    let mut out = [0.0f32; 4];
    for c in 0..3 {
        let f1 = (fg[c] + color * h.cast_shift[c]).clamp(0.0, 1.0);
        let f2 = f1 + lighting * (blend(f1, h.sky_mean[c]) - f1);
        let f3 = f2 + edge * (sky[c] - f2);
        out[c] = ((m * sky[c] + (1.0 - m) * a * f3) / o).clamp(0.0, 1.0);
    }
    out[3] = o.clamp(0.0, 1.0);
    out
}

/// Steps 1–5 of the module doc, shared by both outputs: the refined mask
/// `m`, the edge-light plane `edge` (refine of `m`, present only with Edge
/// Lighting on), the placed adjusted sky, the scene statistics and, with
/// `decontaminate` on, the edge decontamination's grids.
pub struct Prepared {
    pub m: Vec<u16>,
    pub edge: Option<Vec<u16>>,
    pub placement: SkyPlacement,
    pub harmony: Harmony,
    pub decontamination: Option<Decontamination>,
}

impl Prepared {
    /// `(m, band)` at pixel `i`, both in 0…1: the refined mask and the edge
    /// band `max(0, e − m)` (0 without Edge Lighting).
    pub fn mask_at(&self, i: usize) -> (f32, f32) {
        let band = self.edge.as_ref().map_or(0.0, |e| {
            (f32::from(e[i]) - f32::from(self.m[i])).max(0.0) / 65535.0
        });
        (f32::from(self.m[i]) / 65535.0, band)
    }

    /// The foreground step 6 composites at pixel `i`: source `fg` with model
    /// coverage `m0`, decontaminated inside the band, `fg` as is otherwise
    /// or with `decontaminate` off.
    pub fn foreground(&self, i: usize, fg: [f32; 4], m0: u16) -> [f32; 4] {
        self.decontamination.as_ref().map_or(fg, |d| {
            let w = d.width();
            d.foreground((i % w) as u32, (i / w) as u32, fg, m0, self.m[i])
        })
    }

    /// Whether pixel `i` is in the decontaminated band (false with
    /// `decontaminate` off): the "Foreground Edge" layer's mask.
    pub fn in_edge(&self, i: usize, fg: [f32; 4], m0: u16) -> bool {
        self.decontamination.is_some() && Decontamination::in_band(m0, self.m[i], fg[3])
    }
}

/// Steps 3–5 over a `dimensions` picture read through `read`, from the two refined planes.
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    m0: &[u16],
    m: Vec<u16>,
    edge: Option<Vec<u16>>,
    sky: &[u8],
    sky_dims: (u32, u32),
    p: &SkyParams,
    job: JobContext<'_>,
) -> Result<Prepared, String> {
    let adjusted = adjusted_sky(sky, sky_dims, p, job.range(0.45, 0.6))?;
    let placement = SkyPlacement::new(adjusted, sky_dims, dimensions, p);
    let harmony = harmony(&read, &m, &placement, dimensions, job.range(0.6, 0.7))?;
    let decontamination = if p.decontaminate {
        Some(Decontamination::new(
            &read,
            m0,
            dimensions,
            job.range(0.7, 0.75),
        )?)
    } else {
        None
    };
    Ok(Prepared {
        m,
        edge,
        placement,
        harmony,
        decontamination,
    })
}

/// The whole replacement over a `dimensions` picture read through `read`
/// ([`prepare`], then [`pixel`] per pixel). Each output pixel is handed to
/// `write` once, in order.
#[allow(clippy::too_many_arguments)]
pub fn replace(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    m0: &[u16],
    m: Vec<u16>,
    edge: Option<Vec<u16>>,
    sky: &[u8],
    sky_dims: (u32, u32),
    p: &SkyParams,
    job: JobContext<'_>,
    mut write: impl FnMut(usize, [f32; 4]),
) -> Result<(), String> {
    let prepared = prepare(&read, dimensions, m0, m, edge, sky, sky_dims, p, job)?;
    let finish = job.range(0.75, 1.0);
    let w = dimensions.0 as usize;
    let rows = dimensions.1 as usize;
    for y in 0..rows {
        for x in 0..w {
            let i = y * w + x;
            finish.every(i)?;
            let (mi, band) = prepared.mask_at(i);
            let k = prepared.placement.sample(x as u32, y as u32);
            let fg = prepared.foreground(i, read(i), m0[i]);
            write(i, pixel(fg, k, mi, band, &prepared.harmony, p));
        }
        finish.report((y + 1) as f64 / rows as f64, 6)?;
    }
    Ok(())
}
