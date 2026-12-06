// A Levels diagram on dr-raw's card: a photo's histogram over a dark-to-bright ramp, with the
// Black and White points as markers under it.
//   The bars rise (the pixels counted at each brightness), the empty ends of the range light up,
//   the markers slide in to where the histogram starts and ends, and then the tones stretch to
//   fill the whole range while the markers ride back out to the ends with them.
// `bins` is the histogram, values 0-99 from dark to bright (any count); its default is the luma
// histogram of hazy-deer.jpg, the Levels video's photo, in 64 bins. `black` and `white` are the
// points the markers slide in to, as fractions of the range. Timed as shares of the clip to the
// Levels explainer's line (Matilda): bars by "dark to bright", the empty ends by "both ends are
// empty", the markers by "moves Black and White in", the stretch by "spread out".
export const meta = { name: "Doctored levels", durationInFrames: 300 };

export const schema = {
  title:    { type: "string", default: "LEVELS" },
  footer:   { type: "string", default: "" },
  bins:     { type: "string", default: "0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 2 3 4 5 5 7 7 9 11 12 14 17 20 23 26 29 32 37 43 50 58 70 86 90 87 88 90 99 94 73 60 51 39 21 14 11 10 9 9 9 10 11 13 16 39 99 0 0 0" },
  black:    { type: "number", default: 0.22, min: 0, max: 0.9 },
  white:    { type: "number", default: 0.95, min: 0.1, max: 1 },
  bars_at:  { type: "number", default: 0.04, min: 0, max: 1 },
  empty_at: { type: "number", default: 0.34, min: 0, max: 1 },
  slide_at: { type: "number", default: 0.56, min: 0, max: 1 },
  fill_at:  { type: "number", default: 0.76, min: 0, max: 1 },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// A marker under the ramp: a triangle pointing up at x, filled black or white, and its label.
function marker(x, top, u, fill, label, anchor, opacity) {
  const s = 18 * u;
  return `<g opacity="${opacity}">
    <path d="M ${x} ${top} L ${x + s * 0.75} ${top + s * 1.3} L ${x - s * 0.75} ${top + s * 1.3} Z" fill="${fill}"
      stroke="${PAPER}" stroke-width="${2 * u}" stroke-linejoin="round"/>
    ${mono(x, top + s * 1.3 + 26 * u, label, 16 * u, PAPER, 0.85, anchor)}
  </g>`;
}

function levelsStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const bins = props.bins.trim().split(/\s+/).map(Number);
  const n = bins.length;
  const black = props.black, white = Math.max(props.white, props.black + 0.05);
  const rise = interpolate(frame, [props.bars_at * T, (props.bars_at + 0.16) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const empty = interpolate(frame, [props.empty_at * T, (props.empty_at + 0.06) * T,
    (props.slide_at + 0.1) * T, (props.slide_at + 0.16) * T], [0, 1, 1, 0], { clamp: true });
  const slide = interpolate(frame, [props.slide_at * T, (props.slide_at + 0.12) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const fill = interpolate(frame, [props.fill_at * T, (props.fill_at + 0.14) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });

  // The plot, the ramp under it and the markers' row.
  const ph = h * 0.7, py = gy + 34 * u;
  const rampY = py + ph + 12 * u, rampH = 22 * u, markY = rampY + rampH + 8 * u;
  // A level's x: before the stretch, where it sits; with it, mapped from [black, white] onto
  // the whole width (the Levels formula with gamma 1).
  const at = (v) => {
    const stretched = Math.min(1, Math.max(0, (v - black) / (white - black)));
    return gx + w * (v + (stretched - v) * fill);
  };
  let bars = "";
  for (let i = 0; i < n; i++) {
    const v = bins[i] / 99;
    if (v <= 0) continue;
    const x0 = at(i / n), x1 = at((i + 1) / n);
    const bh = ph * 0.92 * Math.min(1, v) * rise;
    bars += `<rect x="${x0}" y="${py + ph - bh}" width="${Math.max(0.5 * u, x1 - x0 - 0.6 * u)}" height="${bh}"
      fill="${PAPER}" opacity="0.82"/>`;
  }
  // The empty ends, lit while the narration names them.
  const ends = `<g opacity="${0.55 * empty}">
      <rect x="${gx}" y="${py}" width="${w * black}" height="${ph}" fill="${BRASS}" opacity="0.28"/>
      <rect x="${gx + w * white}" y="${py}" width="${w * (1 - white)}" height="${ph}" fill="${BRASS}" opacity="0.28"/>
    </g>
    ${mono(gx + w * black / 2, py + ph / 2, "EMPTY", 17 * u, BRASS, empty, "middle")}
    <g transform="rotate(-90 ${gx + w * (1 + white) / 2 + 6 * u} ${py + ph / 2})">
      ${mono(gx + w * (1 + white) / 2 + 6 * u, py + ph / 2, "EMPTY", 17 * u, BRASS, empty, "middle")}
    </g>`;
  const bx = gx + w * black * slide, wx = gx + w * (1 - (1 - white) * slide);
  // The markers slide in, then ride back out to the ends with the stretch.
  const mbx = bx + (gx - bx) * fill, mwx = wx + (gx + w - wx) * fill;
  const ramp = `<defs><linearGradient id="lv-ramp" x1="0" x2="1" y1="0" y2="0">
      <stop offset="0" stop-color="#000000"/><stop offset="1" stop-color="#FFFFFF"/></linearGradient></defs>
    <rect x="${gx}" y="${rampY}" width="${w}" height="${rampH}" fill="url(#lv-ramp)"/>
    <rect x="${gx}" y="${rampY}" width="${w}" height="${rampH}" fill="none" stroke="${PAPER}" stroke-opacity="0.3"
      stroke-width="${1.5 * u}"/>`;
  const caption = fill > 0.05 ? "THE TONES SPREAD OUT TO FILL THE RANGE"
    : slide > 0.05 ? "BLACK AND WHITE MOVE IN TO THE ENDS" : "PIXELS COUNTED AT EACH BRIGHTNESS";
  return `${mono(gx, py - 14 * u, "DARK", 18 * u, BRASS)}${mono(gx + w, py - 14 * u, "BRIGHT", 18 * u, BRASS, 1, "end")}
    <rect x="${gx}" y="${py}" width="${w}" height="${ph}" fill="#000000" opacity="0.35"/>
    ${ends}${bars}
    <rect x="${gx}" y="${py}" width="${w}" height="${ph}" fill="none" stroke="${PAPER}" stroke-opacity="0.3"
      stroke-width="${1.5 * u}"/>
    ${ramp}
    ${marker(mbx, markY, u, "#000000", "BLACK", "start", rise)}
    ${marker(mwx, markY, u, "#FFFFFF", "WHITE", "end", rise)}
    ${mono(gx + w / 2, markY + 92 * u, caption, 16 * u, PAPER, 0.75 * rise, "middle")}`;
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
      ${levelsStage(frame, props, ctx, u, gx, gy, w, h)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
