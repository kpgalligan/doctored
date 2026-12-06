// A Black & White diagram on the house card: the dialog's six colour rows (Reds, Yellows, Greens,
// Cyans, Blues, Magentas, in its order), each a colour swatch, the grey it turns to and its weight
// slider at the dialog's starting mix (40, 60, 40, 60, 20, 80 %).
//   mix — the six colours appear one by one; their greys and weights follow; Blues is ringed and
//         its weight slides down to `blues_to`, its grey darkening; then Yellows is ringed and its
//         weight slides up to `yellows_to`, its grey lightening.
// `marks` (the builder's `mark_words`) gives the clip fractions where the greys appear, Blues moves
// and Yellows moves. The greys are the op's own decomposition (core adjust_mix.rs): the pixel's
// minimum, plus its secondary amount (mid - min) times that secondary's weight, plus its primary
// amount (max - mid) times that primary's weight, clamped. The swatches are pale (saturation 0.5,
// lightness 0.6), so the weights the story moves to stay inside black and white.
export const meta = { name: "Doctored Black & White", durationInFrames: 270 };

export const schema = {
  stage:      { type: "enum", default: "mix", options: ["mix"] },
  title:      { type: "string", default: "BLACK & WHITE" },
  footer:     { type: "string", default: "" },
  blues_to:   { type: "number", default: -0.8, min: -2, max: 3 },
  yellows_to: { type: "number", default: 1.2, min: -2, max: 3 },
  marks:      { type: "string", default: "" },
  x:          { type: "number", default: 434 },
  y:          { type: "number", default: 249 },
  size:       { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:    { type: "boolean", default: true },
  fade_out:   { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const ROWS = ["REDS", "YELLOWS", "GREENS", "CYANS", "BLUES", "MAGENTAS"];
const START = [0.4, 0.6, 0.4, 0.6, 0.2, 0.8];  // AdjustmentSchema.blackAndWhiteDefaults
const BLUES = 4, YELLOWS = 1;

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

// HSL (degrees, 0-1, 0-1) to [r, g, b] in 0-1.
function hslRgb(h, s, l) {
  const hue = ((h % 360) + 360) % 360;
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1));
  const m = l - c / 2;
  const [r, g, b] = hue < 60 ? [c, x, 0] : hue < 120 ? [x, c, 0] : hue < 180 ? [0, c, x]
    : hue < 240 ? [0, x, c] : hue < 300 ? [x, 0, c] : [c, 0, x];
  return [r + m, g + m, b + m];
}

function hex(rgb) {
  return "#" + rgb.map((v) => Math.round(Math.max(0, Math.min(1, v)) * 255).toString(16).padStart(2, "0"))
    .join("");
}

// The op's grey for one colour under six weights (in ROWS order).
function grey(rgb, weights) {
  const order = [0, 1, 2].sort((a, b) => rgb[b] - rgb[a]);
  const [hi, mid, lo] = order;
  const primary = [0, 2, 4][hi];
  // The secondary between the top two channels: R+G yellows, G+B cyans, R+B magentas.
  const pair = [hi, mid].sort().join("");
  const secondary = { "01": 1, "12": 3, "02": 5 }[pair];
  const value = rgb[lo] + (rgb[mid] - rgb[lo]) * weights[secondary] + (rgb[hi] - rgb[mid]) * weights[primary];
  return Math.max(0, Math.min(1, value));
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function mixStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mGrey, mLower, mRaise] = marksOf(props, [0.2, 0.45, 0.72]);
  const ease = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const reveal = (i) => interpolate(frame, [(0.02 + i * 0.03) * T, (0.08 + i * 0.03) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const greyIn = (i) => interpolate(frame, [(mGrey + i * 0.015) * T, (mGrey + 0.06 + i * 0.015) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const lower = ease(mLower + 0.01, mLower + 0.14);
  const raise = ease(mRaise + 0.01, mRaise + 0.14);
  const ringBlues = ease(mLower - 0.03, mLower + 0.02) * (1 - ease(mRaise - 0.03, mRaise + 0.02));
  const ringYellows = ease(mRaise - 0.03, mRaise + 0.02);
  const focus = Math.max(ringBlues, ringYellows);

  const weights = START.slice();
  weights[BLUES] = START[BLUES] + (props.blues_to - START[BLUES]) * lower;
  weights[YELLOWS] = START[YELLOWS] + (props.yellows_to - START[YELLOWS]) * raise;

  const top = gy + 0.11 * h, rowH = 0.148 * h, swH = 0.6 * rowH, swW = 0.13 * w;
  const colourX = gx + 0.16 * w, greyX = gx + 0.39 * w;
  const trackX = gx + 0.6 * w, trackW = 0.25 * w;
  const headerY = gy + 0.06 * h;
  const heads = Math.min(1, reveal(0) * 1.4);
  let out = `${mono(colourX, headerY, "COLOUR", 14 * u, PAPER, 0.55 * heads)}
    ${mono(greyX, headerY, "GREY", 14 * u, PAPER, 0.55 * greyIn(0))}
    ${mono(trackX, headerY, "WEIGHT", 14 * u, PAPER, 0.55 * greyIn(0))}`;

  ROWS.forEach((name, i) => {
    const rgb = hslRgb(i * 60, 0.5, 0.6);
    const cy = top + (i + 0.5) * rowH;
    const ringed = i === BLUES ? ringBlues : i === YELLOWS ? ringYellows : 0;
    const lit = (1 - 0.5 * focus) + 0.5 * focus * (ringed > 0.5 ? 1 : ringed * 2);
    const a = reveal(i) * lit, g = greyIn(i) * lit;
    const value = grey(rgb, weights);
    const fraction = (weights[i] + 2) / 5;  // the slider spans -200 ... 300 %
    const moving = (i === BLUES && lower > 0 && lower < 1) || (i === YELLOWS && raise > 0 && raise < 1);
    const changed = (i === BLUES && lower > 0) || (i === YELLOWS && raise > 0);
    out += `
      ${mono(gx, cy + 6 * u, name, 16 * u, ringed > 0.5 ? BRASS : PAPER, 0.9 * a)}
      <rect x="${colourX}" y="${cy - swH / 2}" width="${swW}" height="${swH}" rx="${8 * u}" fill="${hex(rgb)}"
        opacity="${a}"/>
      <path d="M ${colourX + swW + 0.025 * w} ${cy} L ${greyX - 0.03 * w} ${cy}" stroke="${PAPER}"
        stroke-width="${2.5 * u}" stroke-linecap="round" opacity="${0.6 * g}"/>
      <path d="M ${greyX - 0.03 * w - 9 * u} ${cy - 7 * u} L ${greyX - 0.03 * w} ${cy}
        L ${greyX - 0.03 * w - 9 * u} ${cy + 7 * u}" fill="none" stroke="${PAPER}" stroke-width="${2.5 * u}"
        stroke-linecap="round" stroke-linejoin="round" opacity="${0.6 * g}"/>
      <rect x="${greyX}" y="${cy - swH / 2}" width="${swW}" height="${swH}" rx="${8 * u}"
        fill="${hex([value, value, value])}" stroke="${PAPER}" stroke-opacity="0.25" stroke-width="${1.2 * u}"
        opacity="${g}"/>
      <rect x="${trackX}" y="${cy - 3 * u}" width="${trackW}" height="${6 * u}" rx="${3 * u}" fill="${PAPER}"
        opacity="${0.22 * g}"/>
      <circle cx="${trackX + fraction * trackW}" cy="${cy}" r="${11 * u}" fill="${moving ? BRASS : PAPER}"
        opacity="${g}"/>
      ${mono(trackX + trackW + 0.035 * w, cy + 6 * u, `${Math.round(weights[i] * 100)} %`, 17 * u,
        changed ? BRASS : PAPER, 0.9 * g)}`;
    if (ringed > 0.01) {
      out += `<rect x="${gx - 14 * u}" y="${cy - rowH / 2 + 3 * u}" width="${w + 28 * u}" height="${rowH - 6 * u}"
        rx="${12 * u}" fill="none" stroke="${BRASS}" stroke-width="${2.5 * u}" opacity="${ringed}"/>`;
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
      ${mixStage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
