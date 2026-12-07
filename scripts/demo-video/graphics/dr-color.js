// A colour-management diagram on the house card, in one of three stages.
//   numbers — a petal's blue as numbers tagged sRGB beside its swatch; Convert to Profile turns
//             the tag to DISPLAY P3 and the numbers count to the P3 values of the same colour
//             (computed here: sRGB decoded, through XYZ D65, into Display P3's primaries and the
//             same sRGB tone curve), while the swatch stays exactly as it was.
//   gamut   — CIE 1931 xy: the spectral locus, the sRGB and Display P3 triangles and a sketch
//             of a coated press's gamut (labelled a sketch: a press gamut is a solid, its
//             outline in xy changes with lightness). The photo's petal, leaf and sky are placed
//             from their sRGB values; the two the press cannot hold are ringed, then slide to
//             where the proof puts them (the proofed sRGB values, measured in Doctored).
//   proof   — three swatch columns (petal, leaf, sky): the SCREEN row, the PROOF COLORS row
//             (the measured proof), then the GAMUT WARNING row, where the colours the press
//             cannot hold turn the warning grey.
// `marks` (the builder's `mark_words`) gives the clip fractions where each stage's three steps
// start. Colours are "r,g,b" strings in 0-255 sRGB.
export const meta = { name: "Doctored colour management", durationInFrames: 300 };

export const schema = {
  stage:       { type: "enum", default: "gamut", options: ["numbers", "gamut", "proof"] },
  title:       { type: "string", default: "COLOUR MANAGEMENT" },
  footer:      { type: "string", default: "" },
  marks:       { type: "string", default: "" },
  petal:       { type: "string", default: "3,25,150" },
  petal_proof: { type: "string", default: "42,50,135" },
  leaf:        { type: "string", default: "86,144,22" },
  leaf_proof:  { type: "string", default: "88,145,64" },
  sky:         { type: "string", default: "212,225,242" },
  sky_proof:   { type: "string", default: "214,224,241" },
  outside:     { type: "string", default: "petal,leaf" },
  warning:     { type: "string", default: "#808080" },
  x:           { type: "number", default: 434 },
  y:           { type: "number", default: 175 },
  size:        { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:     { type: "boolean", default: true },
  fade_out:    { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", RED = "#FF5A4E";

// CIE 1931 2° spectral locus, 380-700 nm, as xy.
const LOCUS = [[0.1741, 0.0050], [0.1440, 0.0297], [0.1241, 0.0578], [0.1096, 0.0868],
  [0.0913, 0.1327], [0.0687, 0.2007], [0.0454, 0.2950], [0.0235, 0.4127], [0.0082, 0.5384],
  [0.0039, 0.6548], [0.0139, 0.7502], [0.0389, 0.8120], [0.0743, 0.8338], [0.1142, 0.8262],
  [0.1547, 0.8059], [0.2296, 0.7543], [0.3016, 0.6923], [0.3731, 0.6245], [0.4441, 0.5547],
  [0.5125, 0.4866], [0.5752, 0.4242], [0.6270, 0.3725], [0.6915, 0.3083], [0.7347, 0.2653]];
const SRGB = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]];
const P3 = [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06]];
// A coated press's outline, sketched: cyan, blue, magenta, red, yellow, green.
const PRESS = [[0.16, 0.24], [0.185, 0.128], [0.45, 0.23], [0.61, 0.33], [0.43, 0.48],
  [0.23, 0.51]];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function clamp01(v) {
  return Math.max(0, Math.min(1, v));
}

function rgbOf(text) {
  const parts = String(text).split(",").map(Number);
  return parts.length === 3 && parts.every(Number.isFinite) ? parts : [128, 128, 128];
}

function hex(rgb) {
  return "#" + rgb.map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16)
    .padStart(2, "0")).join("");
}

function decode(v) {
  const c = v / 255;
  return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
}

function encode(v) {
  const c = clamp01(v);
  return 255 * (c <= 0.0031308 ? 12.92 * c : 1.055 * Math.pow(c, 1 / 2.4) - 0.055);
}

function xyz(rgb) {
  const [r, g, b] = rgb.map(decode);
  return [0.4124 * r + 0.3576 * g + 0.1805 * b,
    0.2126 * r + 0.7152 * g + 0.0722 * b,
    0.0193 * r + 0.1192 * g + 0.9505 * b];
}

function chromaticity(rgb) {
  const [X, Y, Z] = xyz(rgb);
  const sum = X + Y + Z || 1;
  return [X / sum, Y / sum];
}

// The same colour's Display P3 numbers (D65, the sRGB tone curve).
function toP3(rgb) {
  const [X, Y, Z] = xyz(rgb);
  return [2.4934969 * X - 0.9313836 * Y - 0.4027108 * Z,
    -0.8294890 * X + 1.7626641 * Y + 0.0236247 * Z,
    0.0358458 * X - 0.0761724 * Y + 0.9568845 * Z].map(encode);
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function timing(frame, T) {
  const ease = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const appear = (at) => interpolate(frame, [at * T, (at + 0.06) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  return { ease, appear };
}

function numbersStage(frame, ctx, u, gx, gy, w, h, props) {
  const [mShow, mConvert, mSame] = marksOf(props, [0.08, 0.38, 0.68]);
  const { ease, appear } = timing(frame, ctx.durationInFrames);
  const source = rgbOf(props.petal);
  const target = toP3(source);
  const t = ease(mConvert, mConvert + 0.14);
  const shown = source.map((v, i) => v + (target[i] - v) * t);
  const a0 = appear(0.02), a1 = appear(mShow);
  const same = ease(mSame, mSame + 0.08);

  const swW = 0.34 * w, swH = 0.66 * h, swX = gx, swY = gy + 0.12 * h;
  let out = `<rect x="${swX}" y="${swY}" width="${swW}" height="${swH}" rx="${12 * u}" fill="${hex(source)}"
      opacity="${a0}"/>
    <rect x="${swX - 6 * u}" y="${swY - 6 * u}" width="${swW + 12 * u}" height="${swH + 12 * u}" rx="${16 * u}"
      fill="none" stroke="${BRASS}" stroke-width="${3 * u}" opacity="${same}"/>
    ${mono(swX, swY + swH + 0.12 * h, "WHAT YOU SEE", 18 * u, PAPER, 0.6 * a0)}`;

  // The profile tag: sRGB, turning to DISPLAY P3.
  const colX = gx + 0.44 * w, tagY = gy + 0.2 * h;
  out += mono(colX, tagY - 0.06 * h, "PROFILE", 16 * u, PAPER, 0.5 * a1);
  const tags = [["sRGB", 1 - t], ["DISPLAY P3", t]];
  for (const [text, o] of tags) {
    out += `<g opacity="${a1 * o}">
      <rect x="${colX}" y="${tagY}" width="${0.3 * w}" height="${0.13 * h}" rx="${0.065 * h}" fill="none"
        stroke="${BRASS}" stroke-width="${2 * u}"/>
      ${mono(colX + 0.15 * w, tagY + 0.088 * h, text, 22 * u, BRASS, 1, "middle")}</g>`;
  }
  // The numbers, counting to the P3 values.
  const numY = gy + 0.56 * h;
  out += mono(colX, numY - 0.1 * h, "THE NUMBERS", 16 * u, PAPER, 0.5 * a1);
  ["R", "G", "B"].forEach((name, i) => {
    out += mono(colX + i * 0.17 * w, numY, `${name} ${Math.round(shown[i])}`, 34 * u, PAPER, 0.95 * a1);
  });
  out += mono(colX, gy + 0.78 * h, "CONVERT TO PROFILE", 18 * u, BRASS, 0.9 * appear(mConvert));
  out += mono(colX, gy + 0.9 * h, "THE SAME COLOUR, NEW NUMBERS", 20 * u, BRASS, same);
  return out;
}

function gamutStage(frame, ctx, u, gx, gy, w, h, props) {
  const [mDots, mOutside, mClip] = marksOf(props, [0.12, 0.42, 0.68]);
  const { ease, appear } = timing(frame, ctx.durationInFrames);
  const k = (0.98 * h) / 0.85;
  const ox = gx + 0.01 * w, oy = gy + 0.99 * h;
  const P = ([x, y]) => [ox + x * k, oy - y * k];
  const path = (points, close) => points.map((p, i) => `${i ? "L" : "M"} ${P(p).join(" ")}`).join(" ")
    + (close ? " Z" : "");
  const a0 = appear(0.02);

  let out = `<g opacity="${a0}">
      <path d="${path(LOCUS, true)}" fill="${PAPER}" fill-opacity="0.05" stroke="${PAPER}" stroke-opacity="0.35"
        stroke-width="${1.5 * u}"/>
      <path d="${path(P3, true)}" fill="none" stroke="${PAPER}" stroke-opacity="0.55" stroke-width="${1.5 * u}"
        stroke-dasharray="${6 * u} ${5 * u}"/>
      <path d="${path(SRGB, true)}" fill="none" stroke="${PAPER}" stroke-opacity="0.85" stroke-width="${2 * u}"/>
      <path d="${path(PRESS, true)}" fill="${BRASS}" fill-opacity="0.12" stroke="${BRASS}" stroke-width="${2.5 * u}"/>
    </g>`;
  // The key: each outline's line and name, under the legend at the right.
  const kx = gx + 0.6 * w;
  [["DISPLAY P3", PAPER, 0.55, `stroke-dasharray="${6 * u} ${5 * u}"`],
    ["sRGB", PAPER, 0.85, ""], ["A COATED PRESS (SKETCH)", BRASS, 1, ""]].forEach(([text, tone, o, dash], i) => {
    const y = gy + (0.55 + i * 0.065) * h;
    out += `<path d="M ${kx} ${y - 6 * u} L ${kx + 34 * u} ${y - 6 * u}" stroke="${tone}" stroke-opacity="${o}"
        stroke-width="${2.5 * u}" ${dash} opacity="${a0}"/>
      ${mono(kx + 50 * u, y, text, 16 * u, tone, 0.9 * a0)}`;
  });

  // The photo's colours, the two outside the press ringed, then moved where the proof puts them.
  const outside = new Set(String(props.outside).split(",").map((s) => s.trim()));
  const clip = ease(mClip, mClip + 0.14);
  const ring = ease(mOutside, mOutside + 0.05);
  const dots = ["petal", "leaf", "sky"].map((name) => {
    const from = rgbOf(props[name]), to = rgbOf(props[`${name}_proof`]);
    const moves = outside.has(name);
    const xy0 = chromaticity(from), xy1 = chromaticity(to);
    const s = moves ? clip : 0;
    const xy = [xy0[0] + (xy1[0] - xy0[0]) * s, xy0[1] + (xy1[1] - xy0[1]) * s];
    const colour = from.map((v, i) => v + (to[i] - v) * s);
    return { name, moves, xy, colour };
  });
  const aDots = appear(mDots);
  for (const dot of dots) {
    const [x, y] = P(dot.xy);
    out += `<circle cx="${x}" cy="${y}" r="${11 * u}" fill="${hex(dot.colour)}" stroke="${PAPER}"
      stroke-width="${2 * u}" opacity="${aDots}"/>`;
    if (dot.moves) {
      out += `<circle cx="${x}" cy="${y}" r="${19 * u}" fill="none" stroke="${RED}" stroke-width="${2.5 * u}"
        opacity="${ring * (1 - clip) * aDots}"/>`;
    }
  }

  // The legend at the right.
  const lx = gx + 0.6 * w;
  dots.forEach((dot, i) => {
    const y = gy + (0.08 + i * 0.14) * h;
    const status = dot.moves ? (clip > 0.5 ? "CLIPPED INTO THE PRESS" : "OUTSIDE THE PRESS")
      : "INSIDE: KEPT AS IT IS";
    const tone = dot.moves ? (clip > 0.5 ? BRASS : RED) : PAPER;
    out += `<rect x="${lx}" y="${y - 22 * u}" width="${34 * u}" height="${34 * u}" rx="${6 * u}"
        fill="${hex(dot.colour)}" stroke="${PAPER}" stroke-opacity="0.3" opacity="${aDots}"/>
      ${mono(lx + 50 * u, y, dot.name.toUpperCase(), 20 * u, PAPER, 0.95 * aDots)}
      ${mono(lx + 50 * u, y + 27 * u, status, 16 * u, tone, 0.9 * aDots * (dot.moves ? Math.max(ring, 0.001) : 1))}`;
  });
  out += mono(lx, gy + 0.8 * h, "RELATIVE COLORIMETRIC:", 16 * u, BRASS, 0.9 * appear(mClip));
  out += mono(lx, gy + 0.87 * h, "IN-GAMUT COLOURS KEPT,", 16 * u, PAPER, 0.8 * appear(mClip));
  out += mono(lx, gy + 0.94 * h, "THE REST CLIPPED", 16 * u, PAPER, 0.8 * appear(mClip));
  return out;
}

function proofStage(frame, ctx, u, gx, gy, w, h, props) {
  const [mProof, mWarn, mNothing] = marksOf(props, [0.2, 0.5, 0.78]);
  const { ease, appear } = timing(frame, ctx.durationInFrames);
  const outside = new Set(String(props.outside).split(",").map((s) => s.trim()));
  const names = ["petal", "leaf", "sky"];
  const rows = [
    { label: "SCREEN", at: 0.02, colour: (n) => rgbOf(props[n]) },
    { label: "PROOF COLORS", at: mProof, colour: (n) => rgbOf(props[`${n}_proof`]) },
    { label: "GAMUT WARNING", at: mWarn,
      colour: (n) => (outside.has(n) ? rgbOf(props.warning.replace("#", "").match(/../g)
        .map((p) => parseInt(p, 16)).join(",")) : rgbOf(props[`${n}_proof`])) },
  ];
  const colX = gx + 0.36 * w, colW = 0.19 * w, gap = 0.025 * w, rowH = 0.2 * h;
  let out = "";
  names.forEach((name, i) => {
    out += mono(colX + i * (colW + gap) + colW / 2, gy + 0.06 * h, name.toUpperCase(), 18 * u, PAPER,
      0.6 * appear(0.02), "middle");
  });
  rows.forEach((row, r) => {
    const y = gy + 0.12 * h + r * (rowH + 0.06 * h);
    const a = appear(row.at);
    out += mono(gx, y + rowH / 2 + 7 * u, row.label, 18 * u, r === 0 ? PAPER : BRASS, 0.92 * a);
    names.forEach((name, i) => {
      out += `<rect x="${colX + i * (colW + gap)}" y="${y}" width="${colW}" height="${rowH}" rx="${10 * u}"
        fill="${hex(row.colour(name))}" stroke="${PAPER}" stroke-opacity="0.25" stroke-width="${1.2 * u}"
        opacity="${a}"/>`;
    });
  });
  out += mono(gx + w / 2, gy + 0.97 * h, "A VIEW ONLY: THE DOCUMENT IS UNTOUCHED", 20 * u, BRASS,
    ease(mNothing, mNothing + 0.06), "middle");
  return out;
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const size = props.size * u, pad = 26 * u, header = 54 * u, footer = 44 * u;
  const x0 = props.x * u, y0 = props.y * u;
  const w = size, h = size * 0.62;
  const boxW = w + pad * 2, boxH = header + h + footer + pad * 0.5;
  const gx = x0 + pad, gy = y0 + header;
  const fadeIn = props.fade_in ? interpolate(frame, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out
    ? interpolate(frame, [ctx.durationInFrames - 9, ctx.durationInFrames - 1], [1, 0], { clamp: true })
    : 1;
  const stage = props.stage === "numbers" ? numbersStage
    : props.stage === "proof" ? proofStage : gamutStage;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
