// A Hue/Saturation diagram on the house card: the colour wheel's six ranges, as the dialog's Range
// pop-up names them (Reds at the top, then Yellows, Greens, Cyans, Blues and Magentas
// anticlockwise), beside a sketch of the Range pop-up and the Hue slider.
//   wheel — the six ranges appear one by one; Range turns from Master to Reds and the other
//           ranges dim; the Hue knob slides to `hue` degrees and the Reds range's own colours
//           turn by that much (an arrow follows them round the rim) while its place on the
//           wheel stays; then the other ranges come back, unchanged.
// The ranges are drawn as 60-degree slices: the dialog's bands are 30 degrees flat with a
// 30-degree ramp each side (HueSaturationSheet's factory Inner 15 and Falloff 30).
export const meta = { name: "Doctored Hue/Saturation", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "wheel", options: ["wheel"] },
  title:    { type: "string", default: "HUE/SATURATION" },
  footer:   { type: "string", default: "" },
  hue:      { type: "number", default: -135, min: -180, max: 180 },
  x:        { type: "number", default: 554 },
  y:        { type: "number", default: 249 },
  size:     { type: "number", default: 760, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const RANGES = ["REDS", "YELLOWS", "GREENS", "CYANS", "BLUES", "MAGENTAS"];

// HSL (degrees, 0-1, 0-1) to #rrggbb: computed here rather than left to the renderer's CSS.
function hsl(h, s, l) {
  const hue = ((h % 360) + 360) % 360;
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1));
  const m = l - c / 2;
  const [r, g, b] = hue < 60 ? [c, x, 0] : hue < 120 ? [x, c, 0] : hue < 180 ? [0, c, x]
    : hue < 240 ? [0, x, c] : hue < 300 ? [x, 0, c] : [c, 0, x];
  const hex = (v) => Math.round((v + m) * 255).toString(16).padStart(2, "0");
  return `#${hex(r)}${hex(g)}${hex(b)}`;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1) {
  return `<text x="${x}" y="${y}" font-family="'Source Sans 3'" font-weight="600" font-size="${size}"
    fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function wheelStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  // Timed to the narration (Matilda, 2026-12-06): "six ranges" ends near 0.27, "Pick one"
  // at 0.39, "Hue turns" at 0.50, "the others stay put" from 0.77 of the beat.
  const reveal = (i) => interpolate(frame, [0.04 * T + i * 0.035 * T, 0.09 * T + i * 0.035 * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const pick = interpolate(frame, [0.38 * T, 0.44 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const turn = interpolate(frame, [0.5 * T, 0.68 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const back = interpolate(frame, [0.77 * T, 0.84 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const dim = 1 - 0.68 * pick * (1 - back);
  const shift = props.hue * turn;

  const cx = gx + 0.27 * w, cy = gy + h / 2;
  const outer = 0.32 * h, inner = 0.13 * h;
  // Hue 0 (red) at the top, hues increasing anticlockwise: a screen angle in degrees.
  const point = (hue, r) => {
    const a = ((90 + hue) * Math.PI) / 180;
    return [cx + r * Math.cos(a), cy - r * Math.sin(a)];
  };
  const slice = (from, to, r0, r1) => {
    const [ax, ay] = point(from, r1), [bx, by] = point(to, r1);
    const [cx1, cy1] = point(to, r0), [dx, dy] = point(from, r0);
    return `M ${ax} ${ay} A ${r1} ${r1} 0 0 0 ${bx} ${by} L ${cx1} ${cy1} A ${r0} ${r0} 0 0 1 ${dx} ${dy} Z`;
  };

  let wheel = "";
  // Reds last, so no neighbour's overlap lies over its turned colours.
  for (const band of [1, 2, 3, 4, 5, 0]) {
    const centre = band * 60, opacity = reveal(band) * (band === 0 ? 1 : dim);
    // Each range in ten 6-degree steps, so its colours run round the wheel.
    for (let k = 0; k < 10; k++) {
      const from = centre - 30 + k * 6, hue = from + 3 + (band === 0 ? shift : 0);
      // 7.2 degrees wide on a 6-degree step: the overlap hides the anti-aliased seams.
      wheel += `<path d="${slice(from, from + 7.2, inner, outer)}" fill="${hsl(hue, 0.78, 0.55)}"
        opacity="${opacity}"/>`;
    }
    // Side labels run away from the wheel, so the arrow round the rim passes inside them.
    const [lx, ly] = point(centre, outer + (band % 3 === 0 ? 28 : 24) * u);
    const anchor = band % 3 === 0 ? "middle" : band < 3 ? "end" : "start";
    const lit = band === 0 ? 1 : 0.5 + 0.5 * dim;
    wheel += mono(lx, ly + 6 * u, RANGES[band], 14 * u, band === 0 && pick > 0 ? BRASS : PAPER,
      reveal(band) * lit * 0.9, anchor);
  }
  // The picked range, ringed.
  const ring = `<path d="${slice(-30, 30, inner - 4 * u, outer + 4 * u)}" fill="none" stroke="${BRASS}"
    stroke-width="${3 * u}" opacity="${pick}"/>`;
  // The arrow round the rim, from red to where the reds now sit.
  let arrow = "";
  if (turn > 0.01) {
    const r = outer + 12 * u;
    const [sx, sy] = point(0, r), [ex, ey] = point(shift, r);
    const large = Math.abs(shift) > 180 ? 1 : 0, sweep = shift < 0 ? 1 : 0;
    const a = ((90 + shift) * Math.PI) / 180, dir = shift < 0 ? 1 : -1;
    // The head points along the arc's travel: its tangent at the end.
    const tx = Math.sin(a) * dir, ty = Math.cos(a) * dir, s = 10 * u;
    const head = `M ${ex + tx * s} ${ey + ty * s} L ${ex - ty * s * 0.6} ${ey + tx * s * 0.6}
      L ${ex + ty * s * 0.6} ${ey - tx * s * 0.6} Z`;
    const fade = 1 - back * 0.6;
    arrow = `<path d="M ${sx} ${sy} A ${r} ${r} 0 ${large} ${sweep} ${ex} ${ey}" fill="none" stroke="${PAPER}"
        stroke-width="${2.5 * u}" stroke-linecap="round" opacity="${0.85 * fade}"/>
      <path d="${head}" fill="${PAPER}" opacity="${0.85 * fade}"/>`;
  }

  // The dialog's two controls, sketched: Range and Hue.
  const px = gx + 0.6 * w, controls = Math.min(1, reveal(5) * 1.2);
  const popY = gy + 0.25 * h, popW = 0.27 * w, popH = 40 * u;
  const named = pick > 0.5 ? "Reds" : "Master";
  const flash = pick > 0 && pick < 1 ? 1 : 0;
  const popup = `${mono(px, popY - 12 * u, "RANGE", 15 * u, PAPER, 0.7)}
    <rect x="${px}" y="${popY}" width="${popW}" height="${popH}" rx="${8 * u}" fill="#FFFFFF"
      fill-opacity="${0.08 + 0.06 * flash}" stroke="${pick > 0.5 ? BRASS : PAPER}"
      stroke-opacity="${pick > 0.5 ? 0.9 : 0.25}" stroke-width="${1.5 * u}"/>
    ${sans(px + 16 * u, popY + 27 * u, named, 21 * u, PAPER)}
    <path d="M ${px + popW - 26 * u} ${popY + 16 * u} l ${6 * u} ${-6 * u} l ${6 * u} ${6 * u}
      M ${px + popW - 26 * u} ${popY + 24 * u} l ${6 * u} ${6 * u} l ${6 * u} ${-6 * u}" fill="none"
      stroke="${PAPER}" stroke-opacity="0.7" stroke-width="${2 * u}" stroke-linecap="round"/>`;
  const sliderY = gy + 0.58 * h, trackW = 0.26 * w;
  const knobX = px + trackW / 2 + (shift / 180) * (trackW / 2);
  const readout = `${Math.round(shift)}°`;
  const slider = `${mono(px, sliderY - 18 * u, "HUE", 15 * u, PAPER, 0.7)}
    <rect x="${px}" y="${sliderY - 3 * u}" width="${trackW}" height="${6 * u}" rx="${3 * u}" fill="${PAPER}"
      opacity="0.22"/>
    <circle cx="${knobX}" cy="${sliderY}" r="${11 * u}" fill="${PAPER}"/>
    ${mono(px + trackW + 16 * u, sliderY + 6 * u, readout, 17 * u, turn > 0 ? BRASS : PAPER, 0.9)}`;
  return `${wheel}${ring}${arrow}<g opacity="${controls}">${popup}${slider}</g>`;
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
      ${wheelStage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
