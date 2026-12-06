// A Quick Mask diagram on the house card: a drawn turquoise van against dark leaves under the
// mode's red tint, and a legend beside it.
//   paint — the red tint covers the whole picture (nothing selected); the Brush sweeps over the
//           van's body and clears the red there, its middle pass running on past the front; the
//           Eraser puts the red back over that spill; then the tint goes and marching ants run
//           round the body.
// `marks` (the builder's `mark_words`) gives the clip fractions where the red appears, the Brush
// starts, the Eraser starts and the ants appear. The tint is the canvas's own (ImageCanvasView
// drawQuickMaskOverlay: red at half opacity where the coverage is 0).
export const meta = { name: "Doctored Quick Mask", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "paint", options: ["paint"] },
  title:    { type: "string", default: "QUICK MASK" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 249 },
  size:     { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const TINT = "rgba(255, 59, 48, 0.5)";  // NSColor.systemRed at half opacity

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1) {
  return `<text x="${x}" y="${y}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${size}"
    letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// The point a fraction `t` of the way along a polyline, and the polyline's length.
function along(points, t) {
  const lengths = points.slice(1).map((p, i) => Math.hypot(p[0] - points[i][0], p[1] - points[i][1]));
  const total = lengths.reduce((a, b) => a + b, 0);
  let left = Math.max(0, Math.min(1, t)) * total;
  for (let i = 0; i < lengths.length; i++) {
    if (left <= lengths[i] || i === lengths.length - 1) {
      const f = lengths[i] ? Math.min(1, left / lengths[i]) : 0;
      return [points[i][0] + (points[i + 1][0] - points[i][0]) * f,
              points[i][1] + (points[i + 1][1] - points[i][1]) * f, total];
    }
    left -= lengths[i];
  }
  return [points[0][0], points[0][1], total];
}

function polyline(points) {
  return points.map((p, i) => `${i ? "L" : "M"} ${p[0]} ${p[1]}`).join(" ");
}

function paintStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mRed, mBrush, mEraser, mAnts] = marksOf(props, [0.06, 0.26, 0.56, 0.78]);
  const ease = (a, b, e = Easing.inOutSine) => interpolate(frame, [a * T, b * T], [0, 1],
    { easing: e, clamp: true });
  const red = ease(mRed, mRed + 0.05) * (1 - ease(mAnts, mAnts + 0.05));
  const brush = ease(mBrush + 0.01, mBrush + 0.2);
  const eraser = ease(mEraser + 0.01, mEraser + 0.1);
  const ants = ease(mAnts + 0.02, mAnts + 0.07);

  const pw = w * 0.6, ph = h, px = gx, py = gy;
  // The van's body, a rounded rectangle (the selection the story paints); the spill bump sits
  // past its front, at the left, where the middle pass runs on into the leaves.
  const vx = px + 0.14 * pw, vy = py + 0.34 * ph, vw = 0.72 * pw, vh = 0.36 * ph, vr = 0.05 * pw;
  const br = 0.1 * ph, bx = vx - 0.55 * br, by = py + 0.53 * ph;
  const body = (attrs) => `<rect x="${vx}" y="${vy}" width="${vw}" height="${vh}" rx="${vr}" ${attrs}/>`;
  const bw = 0.21 * ph;  // the Brush's width
  const passes = [[0.22, 0.4], [0.84, 0.4], [0.84, 0.53], [0.05, 0.53], [0.2, 0.64], [0.84, 0.64]]
    .map(([x, y]) => [px + x * pw, py + y * ph]);
  const rub = [[bx - 0.2 * br, by - 1.3 * br], [bx - 0.2 * br, by + 1.3 * br]];
  const [tipX, tipY, brushLength] = along(passes, brush);
  const [eraseX, eraseY, eraseLength] = along(rub, eraser);

  // Dark leaves and the road, then the van: a white roof, the turquoise body, windows, wheels.
  let leaves = "";
  for (let i = 0; i < 7; i++) {
    leaves += `<rect x="${px}" y="${py + (i / 7) * 0.8 * ph}" width="${pw}" height="${0.8 * ph / 7 + 1}"
      fill="${i % 2 ? "#1E3326" : "#263D2D"}"/>`;
  }
  let windows = "";
  [[0.2, 0.16], [0.4, 0.2], [0.64, 0.16]].forEach(([x, ww]) => {
    windows += `<rect x="${px + x * pw}" y="${py + 0.37 * ph}" width="${ww * pw}" height="${0.1 * ph}"
      rx="${0.012 * pw}" fill="#1B2326"/>`;
  });
  const wheels = [0.3, 0.7].map((x) => `<circle cx="${px + x * pw}" cy="${py + 0.71 * ph}"
      r="${0.075 * ph}" fill="#111416"/>`).join("");
  const scene = `${leaves}
    <rect x="${px}" y="${py + 0.8 * ph}" width="${pw}" height="${0.2 * ph}" fill="#2B2E31"/>
    <rect x="${px + 0.2 * pw}" y="${py + 0.25 * ph}" width="${0.62 * pw}" height="${0.13 * ph}"
      rx="${0.05 * pw}" fill="#E9ECEA"/>
    ${body('fill="#45B4CC"')}${windows}${wheels}`;

  // The tint's mask: white is red. The Brush clears the body and the bump; the Eraser paints
  // the bump red again; once the Eraser runs, the body is redrawn clear, as the Brush left it.
  const mask = `<rect x="${px}" y="${py}" width="${pw}" height="${ph}" fill="#FFF"/>
    ${brush > 0 ? `<g clip-path="url(#dr-qm-paint)"><path d="${polyline(passes)}" fill="none" stroke="#000"
      stroke-width="${bw}" stroke-linecap="round" stroke-linejoin="round"
      stroke-dasharray="${brushLength * brush} ${brushLength * 2}"/></g>` : ""}
    ${eraser > 0 ? `<g clip-path="url(#dr-qm-bump)"><path d="${polyline(rub)}" fill="none" stroke="#FFF"
      stroke-width="${2.4 * br}" stroke-linecap="round"
      stroke-dasharray="${eraseLength * eraser} ${eraseLength * 2}"/></g>
      ${body('fill="#000"')}` : ""}`;

  const brushing = brush > 0 && brush < 1, erasing = eraser > 0 && eraser < 1;
  const legend = [
    ["RED", "NOT SELECTED", ease(mRed, mRed + 0.05)],
    ["BRUSH", "CLEARS THE RED", ease(mBrush, mBrush + 0.05)],
    ["ERASER", "PUTS IT BACK", ease(mEraser, mEraser + 0.05)],
    ["Q AGAIN", "A SELECTION", ease(mAnts, mAnts + 0.05)],
  ];
  const lx = px + pw + 44 * u;
  let rows = "";
  legend.forEach(([key, text, a], i) => {
    const y = py + 0.18 * ph + i * 0.2 * ph;
    rows += `${mono(lx, y, key, 20 * u, BRASS, a)}${mono(lx, y + 34 * u, text, 17 * u, PAPER, 0.85 * a)}`;
  });
  const dash = 12 * u;
  return `<defs>
      <clipPath id="dr-qm-pic"><rect x="${px}" y="${py}" width="${pw}" height="${ph}" rx="${6 * u}"/></clipPath>
      <clipPath id="dr-qm-paint">${body("")}<circle cx="${bx}" cy="${by}" r="${br}"/></clipPath>
      <clipPath id="dr-qm-bump"><circle cx="${bx}" cy="${by}" r="${br}"/></clipPath>
      <mask id="dr-qm-tint" maskUnits="userSpaceOnUse" x="${px}" y="${py}" width="${pw}" height="${ph}">${mask}</mask>
    </defs>
    <g clip-path="url(#dr-qm-pic)">${scene}
      <rect x="${px}" y="${py}" width="${pw}" height="${ph}" fill="${TINT}" mask="url(#dr-qm-tint)"
        opacity="${red}"/>
      <circle cx="${tipX}" cy="${tipY}" r="${bw / 2}" fill="none" stroke="${PAPER}" stroke-width="${2 * u}"
        opacity="${brushing ? 0.9 : 0}"/>
      <circle cx="${eraseX}" cy="${eraseY}" r="${1.2 * br}" fill="none" stroke="${PAPER}"
        stroke-width="${2 * u}" stroke-dasharray="${4 * u} ${4 * u}" opacity="${erasing ? 0.9 : 0}"/>
      ${body(`fill="none" stroke="#FFF" stroke-width="${2.5 * u}" opacity="${ants}"`)}
      ${body(`fill="none" stroke="#000" stroke-width="${2.5 * u}" stroke-dasharray="${dash} ${dash}"
        stroke-dashoffset="${-frame * 0.8 * u}" opacity="${ants}"`)}
    </g>
    <rect x="${px}" y="${py}" width="${pw}" height="${ph}" rx="${6 * u}" fill="none" stroke="${PAPER}"
      stroke-opacity="0.25" stroke-width="${1.2 * u}"/>
    ${rows}`;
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
      ${paintStage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
