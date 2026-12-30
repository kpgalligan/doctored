//! The Rust kernel `blood/raw_local_tone.blood` replaced, kept as its oracle: the core's own code as it stood.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::local_detail_oracle::LocalDetail;
use crate::sampling_presence_oracle::{presence_radii, Presence};

pub const WHITES_BLACKS_SPAN: f64 = 0.25;

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LocalTone {
    pub exposure: f64,
    pub contrast: f64,
    pub highlights: f64,
    pub shadows: f64,
    pub whites: f64,
    pub blacks: f64,
    pub saturation: f64,
    pub clarity: f64,
    pub texture: f64,
    pub sharpness: f64,
    pub noise_reduction: f64,
}

impl LocalTone {
    pub fn validate(&self) -> Result<(), String> {
        let within = |v: f64, low: f64, high: f64| v.is_finite() && (low..=high).contains(&v);
        if !within(self.exposure, -4.0, 4.0)
            || !within(self.highlights, 0.0, 100.0)
            || !within(self.shadows, 0.0, 100.0)
            || !within(self.noise_reduction, 0.0, 100.0)
            || [
                self.contrast,
                self.whites,
                self.blacks,
                self.saturation,
                self.clarity,
                self.texture,
                self.sharpness,
            ]
            .iter()
            .any(|v| !within(*v, -100.0, 100.0))
        {
            return Err("invalid local tone: exposure is -4 to 4 stops, highlights, shadows and noise reduction 0 to 100, every other control -100 to 100".into());
        }
        Ok(())
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    pub fn descriptions(&self, dimensions: (u32, u32)) -> Vec<String> {
        let describe = |op: &str, params: Value| {
            json!({"type":"adjust","evaluation":"precision_v1","op":op,"params":params}).to_string()
        };
        let mut out = Vec::new();
        if self.exposure != 0.0 {
            out.push(describe(
                "exposure",
                json!({"exposure":self.exposure,"evaluation":"document_v2"}),
            ));
        }
        if self.contrast != 0.0 {
            out.push(describe(
                "bcs",
                json!({"contrast":self.contrast / 100.0,"legacy":false}),
            ));
        }
        if self.shadows != 0.0 || self.highlights != 0.0 {
            out.push(describe(
                "shadows_highlights",
                json!({
                    "shadows":{"amount":self.shadows / 100.0,"tone":0.5},
                    "highlights":{"amount":self.highlights / 100.0,"tone":0.5},
                    "radius":presence_radii(dimensions).coarse,
                    "color":0.2,
                    "midtone_contrast":0,
                }),
            ));
        }
        if self.whites != 0.0 || self.blacks != 0.0 {
            let mut params = serde_json::Map::new();
            let mut set = |key: &str, value: f64| {
                params.insert(key.into(), json!(value));
            };
            if self.whites > 0.0 {
                set("white", 1.0 - WHITES_BLACKS_SPAN * self.whites / 100.0);
            } else if self.whites < 0.0 {
                set(
                    "output_white",
                    1.0 + WHITES_BLACKS_SPAN * self.whites / 100.0,
                );
            }
            if self.blacks < 0.0 {
                set("black", WHITES_BLACKS_SPAN * -self.blacks / 100.0);
            } else if self.blacks > 0.0 {
                set("output_black", WHITES_BLACKS_SPAN * self.blacks / 100.0);
            }
            out.push(describe("levels", Value::Object(params)));
        }
        if self.saturation != 0.0 {
            out.push(describe(
                "vibrance",
                json!({"saturation":self.saturation / 100.0}),
            ));
        }
        out
    }

    pub fn presence(&self) -> Option<Presence> {
        (self.clarity != 0.0 || self.texture != 0.0).then_some(Presence {
            texture: self.texture,
            clarity: self.clarity,
            dehaze: 0.0,
        })
    }

    pub fn detail(&self) -> Option<LocalDetail> {
        let detail = LocalDetail {
            sharpness: self.sharpness,
            noise_reduction: self.noise_reduction,
        };
        (!detail.identity()).then_some(detail)
    }

    pub fn reads_plane(&self) -> bool {
        self.shadows != 0.0
            || self.highlights != 0.0
            || self.presence().is_some()
            || self.detail().is_some()
    }
}
