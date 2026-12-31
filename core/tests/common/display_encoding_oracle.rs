//! The Rust kernel `blood/display_encoding.blood` replaced, kept as its oracle: the core's own code as it stood. A profile's curves and encoder are still
//! the core's, reached through `probe_colour`.

use doctored_core::blood::probe_colour::{Encoder as PrecisionToneEncoder, Model as MatrixTrc};

use crate::doc_retouch_oracle::{protected, shaped};

/// `float_document::FLOAT_RANGE_MAX`.
const FLOAT_RANGE_MAX: f32 = 65504.0;

/// `precision_image_build::unit_to_u16`.
fn unit_to_u16(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// E on 0…1: the profile's forward curve through `encoder`, each component
/// clamped to 0…1 (the encoder's own clamp). The ONE in-range encode:
/// [`DisplayEncoding::encode`] at or below white and every display-defined
/// rule (R1, R4, A) call it.
pub fn encode_unit(encoder: &PrecisionToneEncoder, linear: [f64; 3]) -> [f32; 3] {
    encoder.rgb(linear)
}

/// D on 0…1: the profile's own decode (`MatrixTrc::decode_rgb`), in f64.
/// The ONE in-range decode: [`DisplayEncoding::decode`] at or below white
/// and every display-defined rule (R4, A) call it.
pub fn decode_unit(model: &MatrixTrc, code: [f32; 3]) -> [f64; 3] {
    model.decode_rgb(code)
}

/// The encode/decode pair of one document profile (module doc).
pub struct DisplayEncoding<'a> {
    model: &'a MatrixTrc,
    encoder: &'a PrecisionToneEncoder,
    slope: [f64; 3],
}

impl<'a> DisplayEncoding<'a> {
    /// `Err` when a channel's curve has no finite positive slope at white:
    /// the logarithm above white would have no scale.
    pub fn new(model: &'a MatrixTrc, encoder: &'a PrecisionToneEncoder) -> Result<Self, String> {
        let slope = encoder.white_slope();
        if slope.iter().any(|s| !(s.is_finite() && *s > 0.0)) {
            return Err(
                "the document profile's tone curve is flat at white, so it has no display encoding above white"
                    .into(),
            );
        }
        Ok(Self {
            model,
            encoder,
            slope,
        })
    }

    /// One straight linear sample with its RGB encoded; alpha kept.
    pub fn encode(&self, linear: [f32; 4]) -> [f32; 4] {
        let magnitude: [f64; 3] = std::array::from_fn(|c| f64::from(linear[c].abs()));
        let curve = encode_unit(self.encoder, magnitude);
        let mut out = linear;
        for c in 0..3 {
            let code = if magnitude[c] <= 1.0 {
                f64::from(curve[c])
            } else {
                1.0 + self.slope[c] * magnitude[c].ln()
            };
            out[c] = code.copysign(f64::from(linear[c])) as f32;
        }
        out
    }

    /// One encoded sample as linear light, RGB inside `±FLOAT_RANGE_MAX`
    /// whatever the code; alpha kept.
    pub fn decode(&self, code: [f32; 4]) -> [f32; 4] {
        let magnitude: [f64; 3] = std::array::from_fn(|c| f64::from(code[c].abs()));
        let curve = decode_unit(self.model, magnitude.map(|f| f.min(1.0) as f32));
        let mut out = code;
        for c in 0..3 {
            let linear = if magnitude[c] <= 1.0 {
                curve[c]
            } else {
                ((magnitude[c] - 1.0) / self.slope[c]).exp()
            };
            out[c] = linear
                .min(f64::from(FLOAT_RANGE_MAX))
                .copysign(f64::from(code[c])) as f32;
        }
        out
    }

    /// A linear triple through `master` under the Scaled form (module doc,
    /// A), with this encoding's encoder and decode.
    pub fn scaled(&self, rgb: [f32; 3], master: impl Fn([f32; 3]) -> [f32; 3]) -> [f32; 3] {
        through_display(DisplayRule::Scaled, rgb, self.encoder, self.model, master)
    }

    /// The write of one pixel: `result` is the kernel's answer for `code`,
    /// the encoding of `linear`. A component whose result is bitwise its
    /// code keeps `linear`'s bits; any other is decoded. Alpha is the
    /// result's.
    pub fn decode_changed(&self, linear: [f32; 4], code: [f32; 4], result: [f32; 4]) -> [f32; 4] {
        let decoded = self.decode(result);
        let mut out = decoded;
        for c in 0..3 {
            if result[c].to_bits() == code[c].to_bits() {
                out[c] = linear[c];
            }
        }
        out[3] = result[3];
        out
    }
}

/// R1: one straight float sample as its display code. RGB through E after a
/// clamp to 0…1 (`ToneMap::Clip`'s rule, so a value above white compares as
/// white), then the one `unit_to_u16`; alpha through `unit_to_u16`. Bit for
/// bit what `FloatPolicy::display_sample` under Clip quantizes to.
pub fn display_code(encoder: &PrecisionToneEncoder, pixel: [f32; 4]) -> [u16; 4] {
    let rgb = encode_unit(
        encoder,
        [pixel[0], pixel[1], pixel[2]].map(|v| f64::from(v.clamp(0.0, 1.0))),
    );
    [
        unit_to_u16(rgb[0]),
        unit_to_u16(rgb[1]),
        unit_to_u16(rgb[2]),
        unit_to_u16(pixel[3]),
    ]
}

/// X: one straight float sample as its extended-range display sample
/// (module doc, X): `clamp(rgb · gain, ±65504) · alpha` and alpha, each as
/// binary16 bits rounded to nearest-even.
pub fn extended_display_sample(pixel: [f32; 4], gain: f32) -> [u16; 4] {
    let alpha = pixel[3];
    let rgb =
        |v: f32| half::f16::from_f32((v * gain).clamp(-FLOAT_RANGE_MAX, FLOAT_RANGE_MAX) * alpha);
    [
        rgb(pixel[0]).to_bits(),
        rgb(pixel[1]).to_bits(),
        rgb(pixel[2]).to_bits(),
        half::f16::from_f32(alpha).to_bits(),
    ]
}

/// R4: Dodge or Burn on a float layer's linear samples (module doc).
pub struct DodgeBurnLinear {
    exposure: f32,
    range: u8,
    burn: bool,
    protect_tones: bool,
    encoder: PrecisionToneEncoder,
    model: MatrixTrc,
    /// `D(shaped(1))` per channel: the factor above white.
    white: [f64; 3],
    /// `D(shaped(0))` per channel: the shift below zero.
    black: [f64; 3],
}

impl DodgeBurnLinear {
    /// The rule at `exposure` (0…1) over `range` (0 shadows, 1 midtones,
    /// 2 highlights), dodging or burning, through the document's own curves:
    /// `encoder` is E and `model`'s decode D; `protect_tones` is the module
    /// doc's group rule.
    pub fn new(
        exposure: f32,
        range: u8,
        burn: bool,
        protect_tones: bool,
        encoder: PrecisionToneEncoder,
        model: MatrixTrc,
    ) -> Self {
        let white = decode_unit(&model, [shaped(1.0, exposure, range, burn); 3]);
        let black = decode_unit(&model, [shaped(0.0, exposure, range, burn); 3]);
        Self {
            exposure,
            range,
            burn,
            protect_tones,
            encoder,
            model,
            white,
            black,
        }
    }

    /// The fully exposed target `t` of each RGB component (module doc, R4),
    /// in f64 so the caller's lerp rounds once.
    pub fn target(&self, rgb: [f32; 3]) -> [f64; 3] {
        let shaped_triple = if self.protect_tones {
            let mut group = encode_unit(&self.encoder, rgb.map(|v| f64::from(v).clamp(0.0, 1.0)));
            protected(&mut group, self.exposure, self.range, self.burn);
            group
        } else {
            let encoded = encode_unit(&self.encoder, rgb.map(f64::from));
            encoded.map(|v| shaped(v, self.exposure, self.range, self.burn))
        };
        let toned = decode_unit(&self.model, shaped_triple);
        std::array::from_fn(|c| {
            let v = f64::from(rgb[c]);
            if v > 1.0 {
                v * self.white[c]
            } else if v < 0.0 {
                v + self.black[c]
            } else {
                toned[c]
            }
        })
    }

    /// One straight pixel under stroke × selection `coverage` (0…1]:
    /// `v + c·(t − v)` per RGB component in f64, rounded once to f32 and
    /// held to ±65504; alpha kept. An alpha-0 pixel is returned as it is.
    pub fn mixed(&self, pixel: [f32; 4], coverage: f64) -> [f32; 4] {
        if pixel[3] == 0.0 {
            return pixel;
        }
        let target = self.target([pixel[0], pixel[1], pixel[2]]);
        let mut out = pixel;
        for c in 0..3 {
            let v = f64::from(pixel[c]);
            out[c] =
                ((v + coverage * (target[c] - v)) as f32).clamp(-FLOAT_RANGE_MAX, FLOAT_RANGE_MAX);
        }
        out
    }
}

/// Which display form an adjustment takes (module doc, A).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayRule {
    /// `D(master(E(clamp(v,0,1))))`.
    Mapped,
    /// `m·(D(master(E(max(c,0)))) + min(c,0))`, `m = max(1, max rgb)`,
    /// `c = rgb/m`.
    Scaled,
}

/// A linear triple through `master`, a rule defined on encoded numbers in
/// 0…1, under `rule` (module doc, A): `encoder` is E and `model`'s decode D.
/// In f64, rounded once to f32.
pub fn through_display(
    rule: DisplayRule,
    rgb: [f32; 3],
    encoder: &PrecisionToneEncoder,
    model: &MatrixTrc,
    master: impl Fn([f32; 3]) -> [f32; 3],
) -> [f32; 3] {
    match rule {
        DisplayRule::Mapped => {
            let encoded = encode_unit(encoder, rgb.map(|v| f64::from(v).clamp(0.0, 1.0)));
            decode_unit(model, master(encoded)).map(|v| v as f32)
        }
        DisplayRule::Scaled => {
            let m = rgb.iter().fold(1.0_f64, |m, &v| m.max(f64::from(v)));
            let c = rgb.map(|v| f64::from(v) / m);
            let encoded = encode_unit(encoder, c.map(|v| v.max(0.0)));
            let decoded = decode_unit(model, master(encoded));
            std::array::from_fn(|k| (m * (decoded[k] + c[k].min(0.0))) as f32)
        }
    }
}

/// The lines of [`DisplayEncoding::encode`], [`DisplayEncoding::decode`] and [`through_display`]'s Scaled form before
/// they are rounded: E and D of `magnitude`, what E is asked of for `rgb`, and the answer from `decoded`.
pub fn numbers([magnitude, curve, slope]: [f64; 3], rgb: [f32; 3], decoded: [f64; 3]) -> [f64; 8] {
    let code = if magnitude <= 1.0 {
        f64::from(curve as f32)
    } else {
        1.0 + slope * magnitude.ln()
    };
    let linear = if magnitude <= 1.0 {
        curve
    } else {
        ((magnitude - 1.0) / slope).exp()
    };
    let light = linear.min(f64::from(FLOAT_RANGE_MAX));
    let m = rgb.iter().fold(1.0_f64, |m, &v| m.max(f64::from(v)));
    let c = rgb.map(|v| f64::from(v) / m);
    let [r, g, b] = c.map(|v| v.max(0.0));
    let [x, y, z] = std::array::from_fn(|k| m * (decoded[k] + c[k].min(0.0)));
    [code, light, r, g, b, x, y, z]
}
