//! Pixel-center local fields, separate from artwork's area-coverage policy.
//! Soft radial and linear fields retain continuous values until native storage.
//! A brush evaluates only bounded dab rectangles, composes ordered f32 coverage,
//! and quantizes once per command; it never passes through byte coverage.
//!
//! Pixel-center radial smoothstep/linear fields and bounded ordered brush dabs quantize once at
//! native depth; hard radial coverage is a point-center cut, not artwork area integration.
//!
//! The checks, the work and the samples are `blood/raw_local_coverage.blood`; the JSON and the
//! planes' memory are here.
use crate::blood;
use crate::blood_host::refusable;
use crate::job_control::{JobContext, CANCELLED};
use crate::precision_image::filled;
use crate::raw_local_mask::{dimensions, RawLocalMask, RAW_LOCAL_HEADER};
use serde::Deserialize;

/// One dab, in pixels, as it crosses.
#[derive(Clone, Copy, Debug, Deserialize)]
#[repr(C)]
#[serde(deny_unknown_fields)]
pub struct Dab {
    pub center: [f64; 2],
    pub radius: f64,
    pub hardness: f64,
    pub opacity: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushMode {
    Add,
    Subtract,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    // Empty struct variants preserve deny_unknown_fields. Serde's internally
    // tagged unit variants otherwise discard extra object fields silently.
    Empty {},
    Full {},
    Radial {
        center: [f64; 2],
        radius: [f64; 2],
        hardness: f64,
    },
    Linear {
        from: [f64; 2],
        to: [f64; 2],
    },
    Invert {},
    Brush {
        mode: BrushMode,
        dabs: Vec<Dab>,
    },
}
/// 1 inside the `hardness` ellipse, 0 past the whole one, a smoothstep between
/// (`blood/raw_local_coverage.blood`).
pub fn radial(p: [f64; 2], center: [f64; 2], radius: [f64; 2], hardness: f64) -> f64 {
    let mut out = 0.0;
    crate::blood::radial(&[p, center, radius], hardness, &mut out);
    out
}
impl Command {
    pub fn parse(text: &str, w: u32, h: u32) -> Result<Self, String> {
        let command: Self =
            serde_json::from_str(text).map_err(|e| format!("invalid local mask command: {e}"))?;
        command.validate(w, h)?;
        Ok(command)
    }
    /// Every check [`Self::parse`] makes after deserializing, in its order and
    /// with its sentences, on a `w`×`h` plane: `Ok` is the brush's evaluated
    /// pixel count (the sum of its clipped dab rectangles), 0 for any other
    /// command. The Develop Filter's masks (`develop_filter_masks`) build their
    /// pixel-unit strokes and pass them through here.
    pub(crate) fn validate(&self, w: u32, h: u32) -> Result<u64, String> {
        let (code, numbers) = self.lent();
        let mut work = 0;
        refusable(|refusal| {
            blood::local_command_checked(code, &numbers, self.dabs(), w, h, &mut work, refusal)
        })?;
        Ok(work)
    }
    /// The command as it crosses: its place in the enum and its numbers, its [`Self::dabs`] beside them.
    fn lent(&self) -> (u32, [f64; 5]) {
        match *self {
            Self::Empty {} => (0, [0.0; 5]),
            Self::Full {} => (1, [0.0; 5]),
            Self::Radial {
                center: [x, y],
                radius: [across, down],
                hardness,
            } => (2, [x, y, across, down, hardness]),
            Self::Linear {
                from: [x0, y0],
                to: [x1, y1],
            } => (3, [x0, y0, x1, y1, 0.0]),
            Self::Invert {} => (4, [0.0; 5]),
            Self::Brush { .. } => (5, [0.0; 5]),
        }
    }
    fn dabs(&self) -> &[Dab] {
        match self {
            Self::Brush { dabs, .. } => dabs,
            _ => &[],
        }
    }
    pub(crate) fn brush(&self) -> bool {
        matches!(self, Self::Brush { .. })
    }
    pub(crate) fn apply(
        &self,
        prior: Option<&RawLocalMask>,
        w: u32,
        h: u32,
        job: JobContext<'_>,
    ) -> Result<Vec<u8>, String> {
        let n = dimensions(w, h)?;
        let mut bytes = RawLocalMask::empty_bytes(w, h)?;
        if matches!(self, Self::Invert {}) && prior.is_none() {
            return Err("inverting requires a captured local mask".into());
        }
        let prior = prior.map_or(&[][..], |p| &p.encoded()[RAW_LOCAL_HEADER..]);
        let (stored, host) = (&mut bytes[RAW_LOCAL_HEADER..], blood::host(&job));
        let answer = if let Self::Brush { mode, dabs } = self {
            let mut field = filled(n, 0.0)?;
            let add = matches!(mode, BrushMode::Add);
            blood::local_brush(dabs, add, prior, w, h, &mut field, stored, host)
        } else {
            let (code, numbers) = self.lent();
            blood::local_shape(code, &numbers, prior, w, h, stored, host)
        };
        if answer == blood::CANCELLED {
            return Err(CANCELLED.into());
        }
        Ok(bytes)
    }
}
