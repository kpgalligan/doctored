// A Selective Color diagram on the house card: one yellow's four inks, then the same Magenta
// +40 % in the dialog's two methods.
//   A yellow swatch appears with its inks (C, M, Y, K, the op's naive separation: k = 1 - max,
//   each other ink = (1 - channel - k) / (1 - k)); its little magenta is ringed. The RELATIVE row's
//   magenta bar grows to the ink times (1 + amount), and its swatch warms a little; then the
//   ABSOLUTE row's bar grows to the ink plus the amount, and its swatch turns orange.
// `marks` (the builder's `mark_words`) gives the clip fractions where the inks appear, the
// magenta is ringed, Relative moves and Absolute moves. The swatches are cmyk_to_rgb of each ink set (core adjust_math.rs,
// selective_color in adjust_mix.rs), for a pixel wholly in Yellows. The default yellow is the
// Selective Color video's stripe, RGB 242, 207, 50.
export const meta = { name: "Doctored Selective Color", durationInFrames: 270 };

export const schema = {
  title:    { type: "string", default: "SELECTIVE COLOR" },
  footer:   { type: "string", default: "" },
  red:      { type: "number", default: 242, min: 0, max: 255 },
  green:    { type: "number", default: 207, min: 0, max: 255 },
  blue:     { type: "number", default: 50, min: 0, max: 255 },
  amount:   { type: "number", default: 0.4, min: -1, max: 1 },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 249 },
  size:     { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", MAGENTA = "#E0408F";

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function clamp01(v) {
  return Math.max(0, Math.min(1, v));
}

// The op's naive separation of straight RGB in 0-1 (adjust_math::rgb_to_cmyk).
function toCmyk([r, g, b]) {
  const k = 1 - Math.max(r, g, b);
  if (k >= 1) return [0, 0, 0, 1];
  return [(1 - r - k) / (1 - k), (1 - g - k) / (1 - k), (1 - b - k) / (1 - k), k];
}

function toRgb([c, m, y, k]) {
  return [(1 - c) * (1 - k), (1 - m) * (1 - k), (1 - y) * (1 - k)];
}

function hex(rgb) {
  return "#" + rgb.map((v) => Math.round(clamp01(v) * 255).toString(16).padStart(2, "0")).join("");
}

function pct(v) {
  return `${Math.round(v * 100)} %`;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function inkStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mInks, mMagenta, mRelative, mAbsolute] = marksOf(props, [0.1, 0.25, 0.45, 0.72]);
  const ease = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const appear = (at) => interpolate(frame, [at * T, (at + 0.06) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });

  const source = [props.red, props.green, props.blue].map((v) => clamp01(v / 255));
  const inks = toCmyk(source);
  const amount = props.amount;
  const relativeTo = clamp01(inks[1] * (1 + amount));
  const absoluteTo = clamp01(inks[1] + amount);
  const rel = ease(mRelative + 0.01, mRelative + 0.13);
  const abs = ease(mAbsolute + 0.01, mAbsolute + 0.13);
  const ringMagenta = ease(mMagenta, mMagenta + 0.04) * (1 - ease(mRelative - 0.02, mRelative + 0.02));

  let out = "";
  // The yellow and its inks.
  const top = gy + 0.04 * h, swW = 0.16 * w, swH = 0.2 * h;
  const a0 = appear(0.02);
  out += `<rect x="${gx}" y="${top}" width="${swW}" height="${swH}" rx="${8 * u}" fill="${hex(source)}"
    opacity="${a0}"/>`;
  out += mono(gx + swW + 0.04 * w, top + 0.07 * h, "A YELLOW, IN INKS", 16 * u, PAPER, 0.55 * a0);
  const names = ["C", "M", "Y", "K"];
  const inkA = appear(mInks);
  names.forEach((name, i) => {
    const x = gx + swW + 0.04 * w + i * 0.13 * w;
    const isM = i === 1;
    out += mono(x, top + 0.17 * h, `${name} ${Math.round(inks[i] * 100)}`, 22 * u,
      isM && ringMagenta > 0.5 ? BRASS : PAPER, 0.92 * inkA);
    if (isM && ringMagenta > 0.01) {
      out += `<rect x="${x - 10 * u}" y="${top + 0.17 * h - 30 * u}" width="${0.11 * w}" height="${42 * u}"
        rx="${10 * u}" fill="none" stroke="${BRASS}" stroke-width="${2.5 * u}" opacity="${ringMagenta}"/>`;
    }
  });
  out += mono(gx + w, top + 0.07 * h, `MAGENTA ${amount >= 0 ? "+" : ""}${Math.round(amount * 100)} %`,
    18 * u, BRASS, 0.9 * appear(mRelative - 0.04), "end");

  // The two methods: a magenta bar from the ink there to its result, and the colour it makes.
  const rows = [
    { label: "RELATIVE", sum: `${Math.round(inks[1] * 100)} × ${(1 + amount).toFixed(1)}`,
      to: relativeTo, t: rel, at: mRelative },
    { label: "ABSOLUTE", sum: `${Math.round(inks[1] * 100)} + ${Math.round(amount * 100)}`,
      to: absoluteTo, t: abs, at: mAbsolute },
  ];
  const trackX = gx + 0.27 * w, trackW = 0.4 * w, barH = 0.07 * h;
  rows.forEach((row, i) => {
    const cy = gy + (0.47 + i * 0.3) * h;
    const a = appear(row.at - 0.05);
    const live = row.t > 0 && row.t < 1;
    const m = inks[1] + (row.to - inks[1]) * row.t;
    const colour = toRgb([inks[0], m, inks[2], inks[3]]);
    out += `
      ${mono(gx, cy - 4 * u, row.label, 22 * u, row.t > 0 ? BRASS : PAPER, 0.92 * a)}
      ${mono(gx, cy + 30 * u, `M ${row.sum}`, 17 * u, PAPER, 0.55 * a * clamp01(row.t * 3))}
      <rect x="${trackX}" y="${cy - barH / 2}" width="${trackW}" height="${barH}" rx="${barH / 2}" fill="${PAPER}"
        opacity="${0.16 * a}"/>
      <rect x="${trackX}" y="${cy - barH / 2}" width="${Math.max(barH, m * trackW)}" height="${barH}"
        rx="${barH / 2}" fill="${MAGENTA}" opacity="${a * (live ? 1 : 0.9)}"/>
      ${mono(trackX + trackW + 0.025 * w, cy + 7 * u, `M ${pct(m)}`, 20 * u, row.t > 0 ? BRASS : PAPER, 0.9 * a)}
      <rect x="${gx + w - swW}" y="${cy - swH / 2}" width="${swW}" height="${swH}" rx="${8 * u}"
        fill="${hex(colour)}" stroke="${PAPER}" stroke-opacity="0.25" stroke-width="${1.2 * u}" opacity="${a}"/>`;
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
      ${inkStage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
