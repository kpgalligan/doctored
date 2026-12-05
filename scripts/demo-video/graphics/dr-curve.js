// A tone-curve diagram: input left to right, output bottom to top, 0–255, drawn through its
// control points with the natural cubic spline the Curves editor draws (NaturalCurve in
// app/Sources/CurveEditor.swift: flat outside the end points, clamped to 0–255). Each curve
// may ease from one set of points to another, so the diagram moves with the picture.
//
// `curves` is "colour:points" entries joined by ";", where points is "in,out in,out …" and
// "from>to" eases between two sets of the same length:
//   "#FBF8F1:0,0 64,64 192,192 255,255>0,0 64,40 192,216 255,255"
export const meta = { name: "Doctored curve", durationInFrames: 150 };

export const schema = {
  title:        { type: "string", default: "RGB" },
  curves:       { type: "string", default: "#FBF8F1:0,0 64,64 192,192 255,255>0,0 64,40 192,216 255,255" },
  tween_start:  { type: "number", default: 20, min: 0 },
  tween_frames: { type: "number", default: 45, min: 1 },
  x:            { type: "number", default: 80 },
  y:            { type: "number", default: 520 },
  size:         { type: "number", default: 380, min: 120, max: 900 },
  // Off for a clip that continues the one before it, or is continued.
  fade_in:      { type: "boolean", default: true },
  fade_out:     { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";

function parsePoints(text) {
  return text.trim().split(/\s+/).map((pair) => pair.split(",").map(Number));
}

// NaturalCurve: second derivatives by the tridiagonal sweep, zero at both ends.
function natural(points) {
  const n = points.length;
  const xs = points.map((p) => p[0]), ys = points.map((p) => p[1]);
  const h = [], d = [];
  for (let k = 0; k < n - 1; k++) {
    h.push(Math.max(1e-6, xs[k + 1] - xs[k]));
    d.push((ys[k + 1] - ys[k]) / h[k]);
  }
  const m = new Array(n).fill(0);
  if (n > 2) {
    const c = new Array(n).fill(0), r = new Array(n).fill(0);
    for (let i = 1; i < n - 1; i++) {
      const diagonal = 2 * (h[i - 1] + h[i]) - h[i - 1] * c[i - 1];
      c[i] = h[i] / diagonal;
      r[i] = (6 * (d[i] - d[i - 1]) - h[i - 1] * r[i - 1]) / diagonal;
    }
    for (let i = n - 2; i >= 1; i--) m[i] = r[i] - c[i] * m[i + 1];
  }
  return (x) => {
    if (x <= xs[0]) return ys[0];
    if (x >= xs[n - 1]) return ys[n - 1];
    let k = n - 2;
    for (let i = 0; i < n - 1; i++) if (x < xs[i + 1]) { k = i; break; }
    const a = (xs[k + 1] - x) / h[k], b = (x - xs[k]) / h[k];
    const y = a * ys[k] + b * ys[k + 1]
      + ((a * a * a - a) * m[k] + (b * b * b - b) * m[k + 1]) * h[k] * h[k] / 6;
    return Math.max(0, Math.min(255, y));
  };
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const size = props.size * u, pad = 26 * u, header = 54 * u, footer = 40 * u;
  const x0 = props.x * u, y0 = props.y * u;
  const boxW = size + pad * 2, boxH = size + header + footer + pad;
  const gx = x0 + pad, gy = y0 + header;
  const px = (v) => gx + (v / 255) * size;
  const py = (v) => gy + size - (v / 255) * size;
  const mix = interpolate(frame, [props.tween_start, props.tween_start + props.tween_frames], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const fadeIn = props.fade_in ? interpolate(frame, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out
    ? interpolate(frame, [ctx.durationInFrames - 9, ctx.durationInFrames - 1], [1, 0], { clamp: true })
    : 1;

  let grid = "";
  for (let i = 1; i < 4; i++) {
    const g = (size * i) / 4;
    grid += `<path d="M ${gx + g} ${gy} v ${size} M ${gx} ${gy + g} h ${size}" stroke="${PAPER}"
      stroke-opacity="0.12" stroke-width="${1 * u}"/>`;
  }

  const drawn = props.curves.split(";").filter((s) => s.trim()).map((entry) => {
    const split = entry.indexOf(":");
    const color = entry.slice(0, split).trim();
    const sets = entry.slice(split + 1).split(">").map(parsePoints);
    const from = sets[0], to = sets[sets.length - 1];
    const points = from.map((p, i) => [p[0] + (to[i][0] - p[0]) * mix, p[1] + (to[i][1] - p[1]) * mix]);
    const curve = natural(points);
    const path = Array.from({ length: 65 }, (_, i) => (255 * i) / 64)
      .map((x, i) => `${i ? "L" : "M"} ${px(x)} ${py(curve(x))}`).join(" ");
    const dots = points.map((p) => `<circle cx="${px(p[0])}" cy="${py(p[1])}" r="${7 * u}" fill="${INK}"
      stroke="${color}" stroke-width="${3 * u}"/>`).join("");
    return `<path d="${path}" fill="none" stroke="${color}" stroke-width="${4 * u}" stroke-linecap="round"/>${dots}`;
  });

  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      <rect x="${gx}" y="${gy}" width="${size}" height="${size}" fill="#000000" opacity="0.35"/>
      ${grid}
      <path d="M ${gx} ${gy + size} L ${gx + size} ${gy}" stroke="${PAPER}" stroke-opacity="0.28"
            stroke-width="${1.5 * u}" stroke-dasharray="${6 * u} ${6 * u}"/>
      <rect x="${gx}" y="${gy}" width="${size}" height="${size}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.3" stroke-width="${1.5 * u}"/>
      ${drawn.join("")}
      <text x="${gx}" y="${gy + size + 30 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">SHADOWS</text>
      <text x="${gx + size}" y="${gy + size + 30 * u}" text-anchor="end" font-family="'IBM Plex Mono'"
            font-size="${16 * u}" letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">HIGHLIGHTS  →  INPUT</text>
    </g>`);
}
