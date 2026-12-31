//! The detail filters, Develop Filter, Lens Correction and the RAW locals' laws, for
//! `core/tests/blood_{detail,develop}.rs`: each under plain types, with a float layer's visible range
//! as an `Option` and a job as its control.

use crate::adjust_guide::{precision_plane, tone_plane_with_job};
use crate::blood;
use crate::blood_host::Read;
use crate::filter_kernels::{neighborhood_plane_in, Neighborhood, SampleRange};
use crate::job_control::{DrJobControl, JobContext};
use crate::lens_db::{self, Met};
use crate::lens_interp::{self, Row};
use crate::local_detail::LocalDetail;
use crate::raw_local_range::LocalRange;
use crate::raw_local_tone::LocalTone;
use crate::sampling::ColorRange;
use crate::sampling_develop_filter::DevelopFilter;
use crate::sampling_lens::{apply_vignette_stops, LensCorrection};
use crate::sampling_presence::{self, Presence};
use crate::sampling_smart_sharpen::{SharpenRemove, SmartSharpen, TonalFade};

pub use super::probe_sampling::Visible;
pub use crate::lens_model::{Distortion, LensProfile, Tca};

type Planes = Result<Vec<[f32; 4]>, String>;

/// A picture and its size.
pub type Picture<'a> = (&'a [[f32; 4]], (u32, u32));

fn range(visible: Visible) -> SampleRange {
    match visible {
        None => SampleRange::Unit,
        Some((min, max)) => SampleRange::Extended {
            visible: ColorRange { min, max },
        },
    }
}

/// `Neighborhood`, by its operator.
#[derive(Clone, Copy, Debug)]
pub enum Around {
    Gaussian(f64),
    Rank(f64),
    /// Sigma, luminance level, and which halves run.
    Denoise(f64, f64, bool, bool),
}

pub fn neighborhood(
    around: Around,
    (plane, size): Picture,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let of = match around {
        Around::Gaussian(sigma) => Neighborhood::Gaussian { sigma },
        Around::Rank(radius) => Neighborhood::Rank { radius },
        Around::Denoise(sigma, luminance, luma, chroma) => Neighborhood::Denoise {
            sigma,
            luminance,
            luma,
            chroma,
        },
    };
    let job = JobContext::new(control);
    neighborhood_plane_in(of, size, u64::MAX, &range(visible), |i| plane[i], job)
}

/// The whole plane, or with `rows` a band of it at 8 or 16 bits.
pub fn surface(
    (plane, size): Picture,
    radius: u32,
    threshold: f64,
    rows: Option<std::ops::Range<u32>>,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let (job, read) = (JobContext::new(control), |i: usize| plane[i]);
    match rows {
        None => crate::sampling_surface::surface_plane_in(
            read,
            size,
            radius,
            threshold,
            u64::MAX,
            &range(visible),
            job,
        ),
        Some(rows) => {
            let most = rows.end - rows.start;
            crate::sampling_surface::surface_band(
                read,
                size,
                radius,
                threshold,
                rows,
                most,
                u64::MAX,
                job,
            )
        }
    }
}

pub fn airlight(plane: &[[f32; 4]], control: &DrJobControl) -> Result<Option<[f64; 3]>, String> {
    let read = Read(|i: usize| plane[i]);
    sampling_presence::airlight(&read, plane.len(), JobContext::new(control))
}

pub fn veil(
    (plane, size): Picture,
    light: [f64; 3],
    radius: u32,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let read = Read(|i: usize| plane[i]);
    sampling_presence::veil(
        &read,
        size,
        light,
        radius,
        u64::MAX,
        JobContext::new(control),
    )
}

pub fn base_delta(
    (plane, size): Picture,
    radius: u32,
    epsilon_level: f64,
    visible: Visible,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let (range, job) = (range(visible), JobContext::new(control));
    let read = |i: usize| plane[i];
    sampling_presence::base_delta_in(read, size, radius, epsilon_level, u64::MAX, &range, job)
}

fn presence_of([texture, clarity, dehaze]: [f64; 3]) -> Presence {
    Presence {
        texture,
        clarity,
        dehaze,
    }
}

/// Texture, Clarity and Dehaze.
pub fn presence(
    amounts: [f64; 3],
    (plane, size): Picture,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let (range, job) = (range(visible), JobContext::new(control));
    presence_of(amounts).plane_in(|i| plane[i], size, u64::MAX, &range, job)
}

/// The veil's, the fine, the mid and the coarse radius, 0 for a pass that does not run.
pub fn presence_passes(amounts: [f64; 3], size: (u32, u32)) -> [u32; 4] {
    let mut out = [0; 4];
    blood::presence_passes(&[presence_of(amounts)], size.0, size.1, &mut out);
    out
}

/// One pixel dehazed by `amount` under `light` and its veil.
pub fn dehazed(p: [f32; 4], light: [f64; 3], veiled: f32, amount: f64, extended: bool) -> [f32; 4] {
    let mut out = [0.0; 4];
    blood::dehaze_pixel(&p, &light, veiled, amount, extended, &mut out);
    out
}

/// Texture's and Clarity's deltas at a pixel of this luminance whose fine, mid and coarse base deltas
/// are `bases`.
pub fn presence_deltas(amounts: [f64; 3], bases: [f32; 3], luma: f64) -> [f64; 2] {
    let mut out = [0.0; 2];
    blood::presence_deltas(&[presence_of(amounts)], &bases, luma, &mut out);
    out
}

/// Smart Sharpen's settings; `remove` is 0 Gaussian, 1 Lens or 2 Motion, a section its fade, its
/// tonal width and its radius.
#[derive(Clone, Copy, Debug)]
pub struct Sharpen {
    pub amount: f64,
    pub radius: f64,
    pub noise: f64,
    pub remove: usize,
    pub angle: f64,
    pub shadows: (f64, f64, u32),
    pub highlights: (f64, f64, u32),
}

impl Sharpen {
    fn setting(&self) -> SmartSharpen {
        let section = |(fade, tonal_width, radius)| TonalFade {
            fade,
            tonal_width,
            radius,
        };
        SmartSharpen {
            amount: self.amount,
            radius: self.radius,
            noise: self.noise,
            remove: [
                SharpenRemove::Gaussian,
                SharpenRemove::Lens,
                SharpenRemove::Motion,
            ][self.remove],
            angle: self.angle,
            shadows: section(self.shadows),
            highlights: section(self.highlights),
        }
    }

    pub fn fade_weight(&self, shadow: f64, highlight: f64) -> f64 {
        let mut out = 0.0;
        blood::sharpen_fade_weight(&[self.setting().record()], shadow, highlight, &mut out);
        out
    }

    pub fn plane(
        &self,
        (plane, size): Picture,
        visible: Visible,
        control: &DrJobControl,
    ) -> Planes {
        let (range, job) = (range(visible), JobContext::new(control));
        self.setting()
            .plane_in(|i| plane[i], size, u64::MAX, &range, job)
    }
}

/// Sharpness and Noise Reduction; refused as the request is.
pub fn local_detail(
    (sharpness, noise_reduction): (f64, f64),
    (plane, size): Picture,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let detail = LocalDetail {
        sharpness,
        noise_reduction,
    };
    detail.validate()?;
    let (range, job) = (range(visible), JobContext::new(control));
    detail.plane_in(|i| plane[i], size, u64::MAX, &range, job)
}

/// What a local's two sliders come to: Reduce Noise's level, Smart Sharpen's amount and Gaussian Blur's
/// radius, 0 for a stage that does not run.
pub fn local_numbers(sharpness: f64, noise_reduction: f64) -> [f64; 3] {
    let detail = LocalDetail {
        sharpness,
        noise_reduction,
    };
    detail.numbers()
}

/// Reduce Noise's level at a Smart Sharpen percentage, the lens's reach and the motion's length.
pub fn sharpen_numbers(noise: f64, radius: f64) -> (f64, u32, u32) {
    let (mut level, mut lens, mut motion) = (0.0, 0, 0);
    blood::sharpen_numbers(noise, radius, &mut level, &mut lens, &mut motion);
    (level, lens, motion)
}

/// The tone guide at every pixel, in bytes or with f32 coverage.
pub fn guide(
    (plane, (w, h)): Picture,
    radius: f32,
    bytes: bool,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let (read, job) = (|i: usize| plane[i], JobContext::new(control));
    let guide = if bytes {
        tone_plane_with_job(w, h, radius, &read, job)?
    } else {
        precision_plane(w, h, radius, &read, job)?
    };
    let at = |y| (0..w).map(move |x| (x, y));
    Ok((0..h).flat_map(at).map(|(x, y)| guide.at(x, y)).collect())
}

/// Lens Correction's settings, in its own order, with Auto Scale and a profile.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    pub sliders: [f64; 9],
    pub auto_scale: bool,
    pub profile: Option<LensProfile>,
}

/// A caller's own vignette gain.
pub type Gain<'a> = Option<&'a dyn Fn([f32; 3], f32) -> [f32; 3]>;

impl Lens {
    fn setting(&self) -> LensCorrection {
        let s = self.sliders;
        LensCorrection {
            distortion: s[0],
            chromatic_red_cyan: s[1],
            chromatic_blue_yellow: s[2],
            vignette_amount: s[3],
            vignette_midpoint: s[4],
            vertical_perspective: s[5],
            horizontal_perspective: s[6],
            angle: s[7],
            scale: s[8],
            auto_scale: self.auto_scale,
            profile: self.profile,
        }
    }

    /// The exact bypass, and whether the profile's vignetting runs.
    pub fn facts(&self) -> (bool, bool) {
        let lens = self.setting();
        (lens.identity(), lens.profile_vignetting())
    }

    pub fn fill_scale(&self, size: (u32, u32)) -> u32 {
        self.setting().fill_scale(size)
    }

    pub fn source_point(&self, size: (u32, u32), at: [f64; 2], channel: usize) -> Option<[f64; 2]> {
        let (mut out, mut found) = ([0.0; 2], false);
        let record = [self.setting().record()];
        blood::lens_source_point(&record, size.0, size.1, &at, channel, &mut out, &mut found);
        found.then_some(out)
    }

    pub fn plane(
        &self,
        (plane, size): Picture,
        visible: Visible,
        gain: Gain,
        control: &DrJobControl,
    ) -> Planes {
        let (range, job) = (range(visible), JobContext::new(control));
        self.setting()
            .plane_with_gain(|i| plane[i], size, u64::MAX, &range, job, gain)
    }
}

pub fn vignetted(mut p: [f32; 4], stops: f32, extended: bool, gain: Gain) -> [f32; 4] {
    apply_vignette_stops(&mut p, stops, extended, gain);
    p
}

fn develop_of(c: [f64; 13]) -> DevelopFilter {
    DevelopFilter {
        temperature: c[0],
        tint: c[1],
        exposure: c[2],
        contrast: c[3],
        highlights: c[4],
        shadows: c[5],
        whites: c[6],
        blacks: c[7],
        texture: c[8],
        clarity: c[9],
        dehaze: c[10],
        vibrance: c[11],
        saturation: c[12],
    }
}

/// The thirteen controls in the request's order.
pub fn develop(
    controls: [f64; 13],
    (plane, size): Picture,
    visible: Visible,
    control: &DrJobControl,
) -> Planes {
    let (range, job) = (range(visible), JobContext::new(control));
    develop_of(controls).plane_in(|i| plane[i], size, u64::MAX, &range, job)
}

pub fn develop_linear(controls: [f64; 13], rgb: [f32; 3]) -> Result<[f32; 3], String> {
    Ok(develop_of(controls).linear_front()?.apply(rgb))
}

/// A tone request's descriptions on a plane of `size`, or why it is refused.
pub fn tone(request: &str, size: (u32, u32)) -> Result<Vec<String>, String> {
    let tone: LocalTone = serde_json::from_str(request).map_err(|e| e.to_string())?;
    tone.validate()?;
    Ok(tone.descriptions(size))
}

/// A tone's `validate` alone, for numbers JSON cannot write; the controls are in the request's order.
pub fn tone_valid(c: [f64; 11]) -> bool {
    LocalTone {
        exposure: c[0],
        contrast: c[1],
        highlights: c[2],
        shadows: c[3],
        whites: c[4],
        blacks: c[5],
        saturation: c[6],
        clarity: c[7],
        texture: c[8],
        sharpness: c[9],
        noise_reduction: c[10],
    }
    .validate()
    .is_ok()
}

/// A range request's coverage of each Lab, or why it is refused.
pub fn range_coverage(request: &str, labs: &[[f32; 3]]) -> Result<Vec<f32>, String> {
    let range: LocalRange = serde_json::from_str(request).map_err(|e| e.to_string())?;
    range.validate()?;
    Ok(labs.iter().map(|lab| range.coverage(*lab)).collect())
}

/// XYZ to L*a*b*, or back.
pub fn lab(v: [f32; 3], back: bool) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::lab(&v, back, &mut out);
    out
}

/// A base sample's Lab, L* clamped.
pub fn range_lab(xyz: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    blood::local_range_lab(&xyz, &mut out);
    out
}

pub fn range_mean(samples: &[[f32; 3]]) -> [f64; 3] {
    let mut out = [0.0; 3];
    blood::local_range_mean(samples, &mut out);
    out
}

pub fn visible_range(
    plane: &[[f32; 4]],
    control: &DrJobControl,
) -> Result<([f32; 3], [f32; 3]), String> {
    let job = JobContext::new(control);
    let range = crate::precision_sampling::visible_range(plane.iter().copied(), job)?;
    Ok((range.min, range.max))
}

/// A calibration row: its focal length, its model and its terms.
pub type Terms = (f64, &'static str, Vec<f64>);

pub fn rows_at(rows: &[Terms], focal: f64) -> Option<Terms> {
    let rows: Vec<Row> = rows
        .iter()
        .map(|(focal, model, terms)| Row {
            focal: *focal,
            model,
            keys: &[],
            terms: terms.clone(),
        })
        .collect();
    lens_interp::interpolate_rows(&rows, focal).map(|r| (r.focal, r.model, r.terms))
}

pub fn pa_at(rows: &[[f64; 6]], focal: f64, n: f64, d: f64) -> Option<[f64; 3]> {
    lens_interp::pa_at(rows, focal, n, d)
}

/// A lens for the ranking: the words shared and held together, whether it is eligible, its focal range and
/// its crop factor.
pub type Ranked = (u32, u32, bool, [f64; 2], f64);

pub fn rank(lenses: &[Ranked], focal: Option<f64>, crop: Option<f64>) -> Vec<usize> {
    let met: Vec<Met> = lenses
        .iter()
        .map(|&(shared, together, eligible, focal, crop)| Met {
            shared,
            together,
            eligible: eligible.into(),
            focal,
            crop,
        })
        .collect();
    lens_db::rank(&met, focal, crop)
}

pub fn off_frame(plane: (f64, f64), frame: (f64, f64)) -> bool {
    lens_db::off_frame(plane, frame)
}

/// The numbers a guided pass's rings hold at `radius`.
pub fn rings_len((w, h): (u32, u32), radius: u32) -> usize {
    let mut out = 0;
    blood::presence_rings_len(w as usize, h as usize, radius, &mut out);
    out
}
