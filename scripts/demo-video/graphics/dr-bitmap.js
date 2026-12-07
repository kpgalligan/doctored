// A Bitmap diagram on the house card: one grey ramp, black at the left to white at the right, in
// three rows.
//   dots — the Grayscale ramp (256 levels) is drawn first; then the same ramp in black and white
//          only, as Diffusion Dither scatters it, wipes in below it; then as Halftone Screen grows
//          it into round dots on a 45-degree grid.
// `marks` (the builder's `mark_words`) gives the clip fractions where the dither row and the
// halftone row start to wipe in. The dither is the method's own error diffusion (core
// bitmap_method.rs, `DIFFUSION`: Sierra Lite, half the error to the right, a quarter below-left
// and a quarter below, threshold at half grey), on cells of `cell` px; the halftone's dot area is
// the ramp's darkness, its dots touching at about three-quarters dark and filling the cell at
// black, as a round screen's do.
export const meta = { name: "Doctored Bitmap", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "dots", options: ["dots"] },
  title:    { type: "string", default: "BITMAP: ONE BIT A PIXEL" },
  footer:   { type: "string", default: "" },
  cell:     { type: "number", default: 8, min: 4, max: 16 },
  screen:   { type: "number", default: 26, min: 12, max: 48 },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 249 },
  size:     { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const ROWS = [["GRAYSCALE", "256 LEVELS"], ["DIFFUSION DITHER", "BLACK OR WHITE"],
              ["HALFTONE SCREEN", "BLACK OR WHITE"]];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1) {
  return `<text x="${x}" y="${y}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${size}"
    letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// The ramp's grey (0 black ... 1 white) at a fraction `t` of the strip's width.
function rampAt(t) {
  return Math.max(0, Math.min(1, t));
}

// Black runs of the Sierra Lite dither of the ramp on a cols x rows grid, as [row, start, length]:
// serpentine (odd rows right to left), half the error ahead, a quarter below behind and a quarter
// below, white at half grey and above, the error past an edge dropped.
function ditherRuns(cols, rows) {
  const error = [];
  for (let r = 0; r <= rows; r++) error.push(new Float64Array(cols + 2));  // padded one each side
  const runs = [];
  for (let r = 0; r < rows; r++) {
    const black = new Uint8Array(cols);
    const step = r % 2 === 0 ? 1 : -1;
    for (let k = 0; k < cols; k++) {
      const c = step === 1 ? k : cols - 1 - k;
      const value = rampAt((c + 0.5) / cols) + error[r][c + 1];
      const white = value >= 0.5;
      const e = value - (white ? 1 : 0);
      error[r][c + 1 + step] += e * 0.5;
      error[r + 1][c + 1 - step] += e * 0.25;
      error[r + 1][c + 1] += e * 0.25;
      black[c] = white ? 0 : 1;
    }
    let start = -1;
    for (let c = 0; c <= cols; c++) {
      if (c < cols && black[c] && start < 0) start = c;
      if ((c === cols || !black[c]) && start >= 0) {
        runs.push([r, start, c - start]);
        start = -1;
      }
    }
  }
  return runs;
}

// The halftone's dot radius for a darkness `d` on a screen of `s` px: area d while the dots stand
// apart (to d = 0.7), then growing to cover the cell's corners at black.
function dotRadius(d, s) {
  if (d <= 0) return 0;
  if (d <= 0.7) return s * Math.sqrt(d / Math.PI);
  const at = s * Math.sqrt(0.7 / Math.PI);
  return at + (0.72 * s - at) * ((d - 0.7) / 0.3);
}

function strip(index, x, y, w, h, u, props, wipe, id) {
  const clip = `<clipPath id="${id}"><rect x="${x}" y="${y}" width="${w * wipe}" height="${h}"/></clipPath>`;
  let body = "";
  if (index === 0) {
    body = `<defs><linearGradient id="${id}-ramp" x1="0" y1="0" x2="1" y2="0">
        <stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient></defs>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#${id}-ramp)"/>`;
  } else if (index === 1) {
    const cell = props.cell * u;
    const cols = Math.floor(w / cell), rows = Math.floor(h / cell);
    const cw = w / cols, ch = h / rows;
    body = `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#fff"/><g shape-rendering="crispEdges">`;
    // Each run reaches 0.75 px into the next row, and the cells are drawn without anti-aliasing,
    // as a bitmap's pixels are, so no seam shows between rows.
    for (const [r, c, n] of ditherRuns(cols, rows)) {
      body += `<rect x="${(x + c * cw).toFixed(2)}" y="${(y + r * ch).toFixed(2)}" width="${(n * cw).toFixed(2)}"
        height="${(ch + 0.75 * u).toFixed(2)}" fill="#000"/>`;
    }
    body += "</g>";
  } else {
    const s = props.screen * u, k = Math.SQRT1_2;
    body = `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#fff"/>`;
    const span = Math.ceil((w + h) / s) + 2;
    for (let i = -span; i <= span; i++) {
      for (let j = -span; j <= span; j++) {
        const px = x + w / 2 + (i - j) * s * k, py = y + h / 2 + (i + j) * s * k;
        if (px < x - s || px > x + w + s || py < y - s || py > y + h + s) continue;
        const r = dotRadius(1 - rampAt((px - x) / w), s);
        if (r > 0.3 * u) body += `<circle cx="${px.toFixed(2)}" cy="${py.toFixed(2)}" r="${r.toFixed(2)}" fill="#000"/>`;
      }
    }
  }
  return `<defs>${clip}<clipPath id="${id}-box"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${6 * u}"/></clipPath></defs>
    <g clip-path="url(#${id}-box)"><g clip-path="url(#${id})">${body}</g></g>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${6 * u}" fill="none" stroke="${PAPER}"
      stroke-opacity="${0.25 * Math.min(1, wipe * 4)}" stroke-width="${1.2 * u}"/>`;
}

function dotsStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mDither, mScreen] = marksOf(props, [0.3, 0.62]);
  const wipe = (m) => interpolate(frame, [m * T, (m + 0.12) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const appear = (m) => interpolate(frame, [m * T, (m + 0.05) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const starts = [0.02, mDither, mScreen];
  const labelW = 0.27 * w, sx = gx + labelW, sw = w - labelW;
  const rowH = 0.3 * h, stripH = 0.62 * rowH;
  let out = "";
  ROWS.forEach(([name, note], i) => {
    const top = gy + 0.06 * h + i * rowH;
    const shown = appear(starts[i]);
    const current = i === 2 ? appear(mScreen) : i === 1 ? appear(mDither) * (1 - appear(mScreen)) : 0;
    const colour = current > 0.5 ? BRASS : PAPER;
    out += `${mono(gx, top + stripH / 2 - 2 * u, name, 16 * u, colour, 0.92 * shown)}
      ${mono(gx, top + stripH / 2 + 22 * u, note, 13 * u, PAPER, 0.5 * shown)}
      ${shown > 0 ? strip(i, sx, top, sw, stripH, u, props, i === 0 ? appear(0.02) : wipe(starts[i]), `bm${i}`) : ""}`;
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
      ${dotsStage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
