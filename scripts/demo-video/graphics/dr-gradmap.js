// A Gradient Map diagram on the house card: a tone strip (black to white, the pixel's brightness)
// over the map's gradient (`from` to `to`), and three tones of a photo, a midtone, a shadow and a
// highlight, each dropped from its place on the tone strip to the same place on the gradient,
// where it takes that colour.
//   map — the two strips appear; then the midtone, the shadow and the highlight in turn: a grey
//         dot on the tone strip, an arrow down, a ring on the gradient and a swatch of the colour
//         it becomes.
// `marks` (the builder's `mark_words`) gives the clip fractions where the midtone, the shadow and
// the highlight appear. The colours are the op's own at Classic with Smoothness 0 (the sheet's
// Foreground → Background preset): linear interpolation between the two stops in the stored numbers,
// at the pixel's Rec. 709 luma (core gradient map, `style_gradient::gradient_color`).
export const meta = { name: "Doctored Gradient Map", durationInFrames: 240 };

export const schema = {
  stage:    { type: "enum", default: "map", options: ["map"] },
  title:    { type: "string", default: "GRADIENT MAP" },
  footer:   { type: "string", default: "" },
  from:     { type: "string", default: "#2e1a47" },
  to:       { type: "string", default: "#f4a259" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 249 },
  size:     { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
// The three tones in the order they appear, and their luma.
const SAMPLES = [
  { name: "MIDTONE", t: 0.5 },
  { name: "SHADOW", t: 0.16 },
  { name: "HIGHLIGHT", t: 0.86 },
];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function rgbOf(text, fallback) {
  const digits = String(text || "").replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(digits)) return fallback;
  return [0, 2, 4].map((i) => parseInt(digits.slice(i, i + 2), 16) / 255);
}

function hex(rgb) {
  return "#" + rgb.map((v) => Math.round(Math.max(0, Math.min(1, v)) * 255).toString(16).padStart(2, "0"))
    .join("");
}

function mix(a, b, t) {
  return a.map((v, i) => v + (b[i] - v) * t);
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function mapStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const marks = marksOf(props, [0.22, 0.5, 0.72]);
  const from = rgbOf(props.from, [0.18, 0.1, 0.28]), to = rgbOf(props.to, [0.96, 0.64, 0.35]);
  const step = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.outCubic, clamp: true });

  // A label column at the left, the two strips to its right.
  const sx = gx + 0.2 * w, sw = 0.8 * w;
  const toneY = gy + 0.08 * h, gradY = gy + 0.47 * h, stripH = 0.15 * h;
  const swatchY = gradY + stripH + 0.12 * h, swatchS = 0.13 * h;
  const toneIn = step(0.02, 0.1), gradIn = step(0.06, 0.14);
  const gradientId = "gm-ramp";

  let out = `
    <defs>
      <linearGradient id="gm-tone" x1="0" y1="0" x2="1" y2="0">
        <stop offset="0" stop-color="#000000"/><stop offset="1" stop-color="#ffffff"/>
      </linearGradient>
      <linearGradient id="${gradientId}" x1="0" y1="0" x2="1" y2="0">
        <stop offset="0" stop-color="${hex(from)}"/><stop offset="1" stop-color="${hex(to)}"/>
      </linearGradient>
    </defs>
    ${mono(gx, toneY + stripH / 2 + 6 * u, "TONE", 17 * u, PAPER, 0.8 * toneIn)}
    ${mono(gx, gradY + stripH / 2 + 6 * u, "COLOUR", 17 * u, PAPER, 0.8 * gradIn)}
    <rect x="${sx}" y="${toneY}" width="${sw * toneIn}" height="${stripH}" rx="${8 * u}" fill="url(#gm-tone)"
      stroke="${PAPER}" stroke-opacity="0.25" stroke-width="${1.2 * u}"/>
    <rect x="${sx}" y="${gradY}" width="${sw}" height="${stripH}" rx="${8 * u}" fill="url(#${gradientId})"
      opacity="${gradIn}"/>
    ${mono(sx, toneY - 10 * u, "BLACK", 13 * u, PAPER, 0.5 * toneIn)}
    ${mono(sx + sw, toneY - 10 * u, "WHITE", 13 * u, PAPER, 0.5 * toneIn, "end")}`;

  SAMPLES.forEach((sample, i) => {
    const m = marks[i];
    const dot = step(m, m + 0.04), drop = step(m + 0.02, m + 0.1), lands = step(m + 0.08, m + 0.14);
    if (dot <= 0) return;
    const x = sx + sample.t * sw;
    const grey = hex([sample.t, sample.t, sample.t]);
    const colour = hex(mix(from, to, sample.t));
    const top = toneY + stripH + 8 * u, bottom = gradY - 10 * u;
    const tip = top + (bottom - top) * drop;
    // Lit while it is the newest tone, dimmer once the next one comes.
    const next = i + 1 < SAMPLES.length ? step(marks[i + 1], marks[i + 1] + 0.05) : 0;
    const lit = 1 - 0.35 * next;
    out += `
      <circle cx="${x}" cy="${toneY + stripH / 2}" r="${15 * u}" fill="${grey}" stroke="${BRASS}"
        stroke-width="${3 * u}" opacity="${dot * lit}"/>
      <path d="M ${x} ${top} L ${x} ${tip}" stroke="${PAPER}" stroke-width="${2.5 * u}"
        stroke-linecap="round" opacity="${0.75 * dot * lit}"/>`;
    if (drop > 0.05) {
      out += `<path d="M ${x - 8 * u} ${tip - 9 * u} L ${x} ${tip} L ${x + 8 * u} ${tip - 9 * u}"
        fill="none" stroke="${PAPER}" stroke-width="${2.5 * u}" stroke-linecap="round"
        stroke-linejoin="round" opacity="${0.75 * drop * lit}"/>`;
    }
    if (lands > 0) {
      out += `
        <circle cx="${x}" cy="${gradY + stripH / 2}" r="${15 * u}" fill="${colour}" stroke="${BRASS}"
          stroke-width="${3 * u}" opacity="${lands * lit}"/>
        <path d="M ${x} ${gradY + stripH + 6 * u} L ${x} ${swatchY - 6 * u}" stroke="${PAPER}"
          stroke-width="${2 * u}" stroke-dasharray="${4 * u} ${5 * u}" opacity="${0.5 * lands * lit}"/>
        <rect x="${x - swatchS * 0.9}" y="${swatchY}" width="${swatchS * 1.8}" height="${swatchS}"
          rx="${8 * u}" fill="${colour}" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="${1.2 * u}"
          opacity="${lands * lit}"/>
        ${mono(x, swatchY + swatchS + 26 * u, sample.name, 15 * u, i === 0 ? PAPER : BRASS,
          0.85 * lands * lit, "middle")}`;
    }
  });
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
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${mapStage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
