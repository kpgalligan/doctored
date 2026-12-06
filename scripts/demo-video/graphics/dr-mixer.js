// A Channel Mixer diagram on the house card, in Monochrome: the dialog's three source rows (Red,
// Green, Blue), each a weight slider at the Gray row's starting mix (40, 40, 20 %), the Total
// they sum to, and two samples, a leaf green and a sky blue, each with the grey the mix makes.
//   mono — the rows appear one by one, then the samples; their greys follow; Green is ringed and
//          slides up to `green_to` (the Total passes 100 % and both greys clip to white); then
//          Red and Blue are ringed and slide down to `red_to` and `blue_to`, the leaf's grey
//          staying light while the sky's turns dark.
// `marks` (the builder's `mark_words`) gives the clip fractions where the greys appear, Green
// moves and Red and Blue move. A grey is the op's own sum (core adjust_mix.rs): each source
// channel's encoded value times its weight, plus the constant (0 here), clamped to 0...255. The
// Total is the three weights' sum, shown signed and amber above 100 %, as the dialog's readout is.
export const meta = { name: "Doctored Channel Mixer", durationInFrames: 300 };

export const schema = {
  stage:    { type: "enum", default: "mono", options: ["mono"] },
  title:    { type: "string", default: "CHANNEL MIXER: MONOCHROME" },
  footer:   { type: "string", default: "" },
  red_to:   { type: "number", default: 0, min: -2, max: 2 },
  green_to: { type: "number", default: 1.6, min: -2, max: 2 },
  blue_to:  { type: "number", default: -0.6, min: -2, max: 2 },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 249 },
  size:     { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", AMBER = "#F28C28";
const ROWS = ["RED", "GREEN", "BLUE"];
const DOTS = ["#E5484D", "#46A758", "#3E7BFA"];
const START = [0.4, 0.4, 0.2];  // the core's MIXER_GRAY row
const SAMPLES = [["LEAVES", [110, 150, 50]], ["SKY", [120, 160, 220]]];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function hex(rgb) {
  return "#" + rgb.map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, "0"))
    .join("");
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function ring(x, y, w, h, u, opacity) {
  return opacity > 0.01 ? `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${12 * u}" fill="none"
    stroke="${BRASS}" stroke-width="${2.5 * u}" opacity="${opacity}"/>` : "";
}

function monoStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mGrey, mGreen, mOthers] = marksOf(props, [0.25, 0.5, 0.72]);
  const ease = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const reveal = (i) => interpolate(frame, [(0.02 + i * 0.04) * T, (0.08 + i * 0.04) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const greyIn = (i) => interpolate(frame, [(mGrey + i * 0.02) * T, (mGrey + 0.06 + i * 0.02) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  // The narration names Green and the others about a second apart, so Green's slide is quick
  // and the end state holds through the line's last words.
  const green = ease(mGreen + 0.01, mGreen + 0.09);
  const others = ease(mOthers + 0.01, mOthers + 0.12);
  const ringGreen = ease(mGreen - 0.03, mGreen + 0.02) * (1 - ease(mOthers - 0.03, mOthers + 0.02));
  const ringOthers = ease(mOthers - 0.03, mOthers + 0.02);

  const weights = [
    START[0] + (props.red_to - START[0]) * others,
    START[1] + (props.green_to - START[1]) * green,
    START[2] + (props.blue_to - START[2]) * others,
  ];
  const total = Math.round((weights[0] + weights[1] + weights[2]) * 100);

  // Left: the three source rows and the Total. Right: the two samples.
  const top = gy + 0.12 * h, rowH = 0.2 * h;
  const trackX = gx + 0.16 * w, trackW = 0.24 * w, readX = trackX + trackW + 0.11 * w;
  const sampleX = gx + 0.62 * w, swW = 0.12 * w, swH = 0.16 * h, greyX = sampleX + 0.24 * w;
  const headerY = gy + 0.06 * h;
  let out = `${mono(gx, headerY, "SOURCE", 14 * u, PAPER, 0.55 * reveal(0))}
    ${mono(trackX, headerY, "WEIGHT", 14 * u, PAPER, 0.55 * reveal(0))}
    ${mono(sampleX, headerY, "COLOUR", 14 * u, PAPER, 0.55 * reveal(3))}
    ${mono(greyX, headerY, "GREY", 14 * u, PAPER, 0.55 * greyIn(0))}`;

  ROWS.forEach((name, i) => {
    const cy = top + (i + 0.5) * rowH;
    const ringed = i === 1 ? ringGreen : ringOthers;
    const a = reveal(i);
    const fraction = (weights[i] + 2) / 4;  // the slider spans -200 ... 200 %
    const moving = i === 1 ? green > 0 && green < 1 : others > 0 && others < 1;
    const changed = i === 1 ? green > 0 : others > 0;
    out += `
      <circle cx="${gx + 9 * u}" cy="${cy}" r="${8 * u}" fill="${DOTS[i]}" opacity="${a}"/>
      ${mono(gx + 26 * u, cy + 6 * u, name, 16 * u, ringed > 0.5 ? BRASS : PAPER, 0.9 * a)}
      <rect x="${trackX}" y="${cy - 3 * u}" width="${trackW}" height="${6 * u}" rx="${3 * u}" fill="${PAPER}"
        opacity="${0.22 * a}"/>
      <rect x="${trackX + trackW / 2 - 1 * u}" y="${cy - 9 * u}" width="${2 * u}" height="${18 * u}"
        fill="${PAPER}" opacity="${0.3 * a}"/>
      <circle cx="${trackX + fraction * trackW}" cy="${cy}" r="${11 * u}" fill="${moving ? BRASS : PAPER}"
        opacity="${a}"/>
      ${mono(readX, cy + 6 * u, `${Math.round(weights[i] * 100)} %`, 17 * u, changed ? BRASS : PAPER,
        0.9 * a, "end")}
      ${ring(gx - 14 * u, cy - rowH / 2 + 4 * u, readX - gx + 28 * u, rowH - 8 * u, u, ringed)}`;
  });
  const totalY = top + 3.5 * rowH;
  const tA = reveal(2);
  out += `
    <path d="M ${gx} ${totalY - rowH / 2} L ${readX} ${totalY - rowH / 2}" stroke="${PAPER}"
      stroke-width="${1.2 * u}" opacity="${0.25 * tA}"/>
    ${mono(gx + 26 * u, totalY + 6 * u, "TOTAL", 16 * u, PAPER, 0.9 * tA)}
    ${mono(readX, totalY + 6 * u, `${total >= 0 ? "+" : ""}${total} %`, 17 * u, total > 100 ? AMBER : PAPER,
      0.9 * tA, "end")}`;

  SAMPLES.forEach(([name, rgb], i) => {
    const cy = top + (0.8 + i * 1.9) * rowH;
    const a = reveal(3 + i), g = greyIn(i);
    const value = Math.max(0, Math.min(255, rgb[0] * weights[0] + rgb[1] * weights[1] + rgb[2] * weights[2]));
    const arrowA = sampleX + swW + 0.025 * w, arrowB = greyX - 0.025 * w;
    out += `
      ${mono(sampleX, cy - swH / 2 - 10 * u, name, 14 * u, PAPER, 0.75 * a)}
      <rect x="${sampleX}" y="${cy - swH / 2}" width="${swW}" height="${swH}" rx="${8 * u}" fill="${hex(rgb)}"
        opacity="${a}"/>
      <path d="M ${arrowA} ${cy} L ${arrowB} ${cy}" stroke="${PAPER}" stroke-width="${2.5 * u}"
        stroke-linecap="round" opacity="${0.6 * g}"/>
      <path d="M ${arrowB - 9 * u} ${cy - 7 * u} L ${arrowB} ${cy} L ${arrowB - 9 * u} ${cy + 7 * u}" fill="none"
        stroke="${PAPER}" stroke-width="${2.5 * u}" stroke-linecap="round" stroke-linejoin="round"
        opacity="${0.6 * g}"/>
      <rect x="${greyX}" y="${cy - swH / 2}" width="${swW}" height="${swH}" rx="${8 * u}"
        fill="${hex([value, value, value])}" stroke="${PAPER}" stroke-opacity="0.25" stroke-width="${1.2 * u}"
        opacity="${g}"/>
      ${mono(greyX + swW / 2, cy + swH / 2 + 24 * u, value >= 255 ? "CLIPS" : "", 14 * u, AMBER, 0.9 * g,
        "middle")}`;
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
      ${monoStage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
