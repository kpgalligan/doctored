//! Sky Replacement's kernels for `core/tests/blood_sky.rs`: each under plain types, with a job as its
//! control, and what an answer hides.

use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::job_control::{DrJobControl, JobContext};
use crate::sky_decontaminate::Decontamination;
use crate::sky_group;
use crate::sky_harmonize::{self, Harmony, Prepared, SkyPlacement};

/// The parameters of a request.
pub struct Params(sky_harmonize::SkyParams);

impl Params {
    pub fn parse(json: &str) -> Result<Params, String> {
        sky_harmonize::SkyParams::parse(json).map(Params)
    }
}

pub fn edge_radii(size: (u32, u32), coverage: (u32, u32), p: &Params) -> (f32, f32, f32) {
    sky_harmonize::edge_radii(size, coverage, &p.0)
}

pub fn clamp_offset(canvas: (u32, u32), sky: (u32, u32), scale: f64, offset: [f64; 2]) -> [f64; 2] {
    sky_harmonize::clamp_offset(canvas, sky, scale, offset)
}

pub fn coverage_at(
    coverage: &[u16],
    grid: (u32, u32),
    size: (u32, u32),
    control: &DrJobControl,
) -> Result<Vec<u16>, String> {
    sky_harmonize::coverage_at(coverage, grid, size, JobContext::new(control))
}

/// A coverage's read before it is a code.
pub fn coverage_sample(coverage: &[u16], grid: (u32, u32), at: (f64, f64)) -> f64 {
    let mut out = 0.0;
    blood::sky_coverage_sample(coverage, &[grid.0, grid.1], at.0, at.1, &mut out);
    out
}

pub fn adjusted_sky(
    rgba8: &[u8],
    size: (u32, u32),
    p: &Params,
    control: &DrJobControl,
) -> Result<Vec<[f32; 4]>, String> {
    sky_harmonize::adjusted_sky(rgba8, size, &p.0, JobContext::new(control))
}

/// A sky over a canvas.
pub struct Placement(SkyPlacement);

impl Placement {
    pub fn new(sky: Vec<[f32; 4]>, size: (u32, u32), canvas: (u32, u32), p: &Params) -> Self {
        Placement(SkyPlacement::new(sky, size, canvas, &p.0))
    }

    /// The scale and the origin.
    pub fn numbers(&self) -> [f64; 3] {
        let placed = &self.0.placed[0];
        [placed.s, placed.origin[0], placed.origin[1]]
    }

    /// The premultiplied read at a canvas pixel before it is f32.
    pub fn sample(&self, x: usize, y: usize) -> [f64; 4] {
        let mut out = [0.0; 4];
        blood::sky_sample(&self.0.placed, &self.0.sky, x, y, &mut out);
        out
    }
}

/// The sky's mean and the cast shift.
pub fn harmony(
    read: impl Fn(usize) -> [f32; 4],
    coverage: &[u16],
    placement: &Placement,
    size: (u32, u32),
    control: &DrJobControl,
) -> Result<[[f32; 3]; 2], String> {
    let job = JobContext::new(control);
    let h = sky_harmonize::harmony(read, coverage, &placement.0, size, job)?;
    Ok([h.sky_mean, h.cast_shift])
}

/// The sums [`harmony`] divides: the weights', the sky's and the old sky's.
pub fn weighed(
    read: impl Fn(usize) -> [f32; 4],
    coverage: &[u16],
    placement: &Placement,
    width: usize,
) -> [f64; 7] {
    let mut out = [0.0; 7];
    let read = Read(read);
    let host = Hosted::<dyn Pixels>::new(&read);
    let (placed, sky) = (&placement.0.placed, &placement.0.sky);
    blood::sky_weighed(coverage, placed, sky, width, &mut out, host.context());
    out
}

fn harmony_of([sky_mean, cast_shift]: [[f32; 3]; 2]) -> Harmony {
    Harmony {
        sky_mean,
        cast_shift,
    }
}

/// One output pixel; `masks` is the refined mask and the band.
pub fn pixel(
    fg: [f32; 4],
    sky: [f32; 3],
    masks: [f32; 2],
    harmony: [[f32; 3]; 2],
    p: &Params,
) -> [f32; 4] {
    let mut out = [0.0; 4];
    let harmony = [harmony_of(harmony)];
    blood::sky_pixel(&fg, &sky, &masks, &harmony, &p.0.sliders(), &mut out);
    out
}

/// The color curves and the lighting curves of a harmony.
#[allow(clippy::type_complexity)]
pub fn curves(harmony: [[f32; 3]; 2]) -> [[[[f64; 2]; 2]; 3]; 2] {
    let made = sky_group::foreground_curves(&harmony_of(harmony));
    [made.color, made.lighting]
}

/// The decontamination's grids.
pub struct Cells(Decontamination);

impl Cells {
    pub fn new(
        read: impl Fn(usize) -> [f32; 4],
        m0: &[u16],
        size: (u32, u32),
        control: &DrJobControl,
    ) -> Result<Cells, String> {
        Decontamination::new(read, m0, size, JobContext::new(control)).map(Cells)
    }

    /// The sky's cells, the foreground's, and both whole sums.
    #[allow(clippy::type_complexity)]
    pub fn sums(&self) -> (&[[f64; 4]], &[[f64; 4]], [[f64; 4]; 2]) {
        let g = &self.0.grids;
        (&self.0.sky, &self.0.fore, [g.sky_total, g.fore_total])
    }

    /// A pixel's solve in binary64; `coverage` is the model's and the refined mask.
    pub fn solved(&self, at: (u32, u32), fg: [f32; 4], coverage: [u16; 2]) -> [f64; 3] {
        let mut out = [0.0; 3];
        blood::sky_solved(
            std::slice::from_ref(&self.0.grids),
            &self.0.sky,
            &self.0.fore,
            &[at.0, at.1],
            &fg,
            &coverage,
            &mut out,
        );
        out
    }
}

/// What the refine made of a coverage: the coverage, the mask, and the edge-light plane.
pub struct Masks<'a> {
    pub m0: &'a [u16],
    pub m: &'a [u16],
    pub edge: Option<&'a [u16]>,
}

fn prepared(
    read: impl Fn(usize) -> [f32; 4],
    size: (u32, u32),
    masks: &Masks,
    (sky, sky_size): (&[u8], (u32, u32)),
    p: &Params,
    job: JobContext<'_>,
) -> Result<Prepared, String> {
    let (m, edge) = (masks.m.to_vec(), masks.edge.map(<[u16]>::to_vec));
    sky_harmonize::prepare_refined(read, size, masks.m0, m, edge, sky, sky_size, &p.0, job)
}

/// The one-layer output from the refined planes on.
pub fn replace(
    read: impl Fn(usize) -> [f32; 4],
    size: (u32, u32),
    masks: &Masks,
    sky: (&[u8], (u32, u32)),
    p: &Params,
    control: &DrJobControl,
) -> Result<Vec<[f32; 4]>, String> {
    let job = JobContext::new(control);
    let prepared = prepared(&read, size, masks, sky, p, job)?;
    let mut out = Vec::new();
    prepared.composite(
        read,
        size,
        masks.m0,
        &p.0,
        job.range(0.75, 1.0),
        |i, pixel| {
            assert_eq!(i, out.len());
            out.push(pixel);
        },
    )?;
    Ok(out)
}

/// The sky layer's planes (its mask fourth) and the edge layer's, from the refined planes on.
#[allow(clippy::type_complexity)]
pub fn group_planes(
    read: impl Fn(usize) -> [f32; 4],
    size: (u32, u32),
    masks: &Masks,
    sky: (&[u8], (u32, u32)),
    p: &Params,
    control: &DrJobControl,
) -> Result<(Vec<[f32; 4]>, Vec<([f32; 4], bool)>), String> {
    let job = JobContext::new(control);
    let prepared = prepared(&read, size, masks, sky, p, job)?;
    let (mut skies, mut edges) = (Vec::new(), Vec::new());
    let range = job.range(0.75, 0.9);
    sky_group::sky_planes(&prepared, size, &p.0, range, |i, [r, g, b], mask| {
        assert_eq!(i, skies.len());
        skies.push([r, g, b, mask]);
    })?;
    let range = job.range(0.9, 1.0);
    sky_group::edge_planes(
        read,
        masks.m0,
        &prepared,
        size,
        range,
        |i, pixel, inside| {
            assert_eq!(i, edges.len());
            edges.push((pixel, inside));
        },
    )?;
    Ok((skies, edges))
}
