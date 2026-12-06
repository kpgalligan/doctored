// A subject-selection diagram on dr-curve's card: a drawn photo of a wrapped figure on a
// forest floor, in one of three stages.
//   find — a scan crosses the photo, then marching ants close around the subject and the
//          background dims: Select Subject.
//   edge — a magnified edge where a fringe crosses it: the hard selection cuts the strands,
//          an edge band opens around it and a brush travels down the band, bringing each
//          strand into the selection as it passes: Select and Mask.
//   mask — the subject on a checkerboard, its background hidden by a layer mask, shown
//          again and hidden again; the layer row draws the photo beside its mask.
export const meta = { name: "Doctored mask", durationInFrames: 210 };

export const schema = {
  stage:    { type: "enum", default: "find", options: ["find", "edge", "mask"] },
  title:    { type: "string", default: "SELECT SUBJECT" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 560 },
  y:        { type: "number", default: 150 },
  size:     { type: "number", default: 800, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564", EMBER = "#F4653F";
const CREAM = "#ECE4D2", PINK = "#E2A0A6", GREY = "#8F969C", SAGE = "#8DA889";

// The figure in a 100 x 100 box: a hood over a face, the blanket flaring to the ground.
const FIGURE = "M 50 10 C 62 10 68 20 68 32 C 68 44 74 52 76 62 C 79 72 86 80 88 90 "
  + "L 12 90 C 14 80 21 72 24 62 C 26 52 32 44 32 32 C 32 20 38 10 50 10 Z";

function figure(k, ox, oy) {
  // `k` scales the 100-unit box, placed at (ox, oy).
  const p = (x, y) => `${ox + x * k} ${oy + y * k}`;
  const path = FIGURE.replace(/(-?\d+(?:\.\d+)?) (-?\d+(?:\.\d+)?)/g, (_, x, y) => p(+x, +y));
  let stripes = "";
  for (const y of [44, 58, 72, 84]) {
    stripes += `<path d="M ${p(0, y)} L ${p(100, y - 3)}" stroke="${PINK}" stroke-width="${2.6 * k}"/>`;
  }
  for (const x of [40, 47, 56, 63]) {
    stripes += `<path d="M ${p(x, 30)} L ${p(x + (x - 50) * 0.5, 92)}" stroke="${GREY}"
      stroke-width="${1.4 * k}" stroke-opacity="0.8"/>`;
  }
  return { path, body: `
    <path d="${path}" fill="${CREAM}"/>
    <g clip-path="url(#dr-mask-figure)">${stripes}</g>
    <ellipse cx="${ox + 50 * k}" cy="${oy + 26 * k}" rx="${10 * k}" ry="${9.5 * k}" fill="#C69C74"/>
    <ellipse cx="${ox + 50 * k}" cy="${oy + 31 * k}" rx="${6 * k}" ry="${4.2 * k}" fill="#3A3330"/>
    <circle cx="${ox + 45.5 * k}" cy="${oy + 24 * k}" r="${1.9 * k}" fill="#15110F"/>
    <circle cx="${ox + 54.5 * k}" cy="${oy + 24 * k}" r="${1.9 * k}" fill="#15110F"/>` };
}

function forest(x, y, w, h) {
  let leaves = "";
  const spots = [[0.08, 0.2, 0.16], [0.22, 0.05, 0.12], [0.78, 0.12, 0.18], [0.93, 0.35, 0.14],
    [0.12, 0.6, 0.12], [0.86, 0.66, 0.15], [0.45, 0.02, 0.1], [0.62, 0.22, 0.09]];
  for (const [sx, sy, r] of spots) {
    leaves += `<circle cx="${x + sx * w}" cy="${y + sy * h}" r="${r * w}" fill="${SAGE}" opacity="0.18"/>`;
  }
  return `
    <defs><linearGradient id="dr-mask-ground" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#2D4A2B"/><stop offset="0.55" stop-color="#34402A"/>
      <stop offset="1" stop-color="#3A2C22"/></linearGradient></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-mask-ground)"/>${leaves}`;
}

function checker(x, y, w, h, side) {
  let cells = `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#3A3F3C"/>`;
  for (let j = 0; j * side < h; j++) {
    for (let i = (j % 2); i * side < w; i += 2) {
      cells += `<rect x="${x + i * side}" y="${y + j * side}" width="${Math.min(side, w - i * side)}"
        height="${Math.min(side, h - j * side)}" fill="#525853"/>`;
    }
  }
  return cells;
}

function ants(path, width, frame) {
  return `<path d="${path}" fill="none" stroke="#000" stroke-width="${width}"/>
    <path d="${path}" fill="none" stroke="#FFF" stroke-width="${width}"
          stroke-dasharray="${width * 4} ${width * 4}" stroke-dashoffset="${-frame * width * 0.6}"/>`;
}

function photoStage(frame, props, ctx, u, gx, gy, w, h) {
  const k = h / 100, ox = gx + w / 2 - 50 * k, oy = gy;
  const f = figure(k, ox, oy);
  const T = ctx.durationInFrames;
  const clip = `<clipPath id="dr-mask-figure"><path d="${f.path}"/></clipPath>
    <clipPath id="dr-mask-photo"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath>`;
  if (props.stage === "find") {
    const scan = interpolate(frame, [12, 42], [0, 1], { easing: Easing.inOutCubic, clamp: true });
    const scanOn = interpolate(frame, [12, 16], [0, 1], { clamp: true })
      * interpolate(frame, [40, 46], [1, 0], { clamp: true });
    const found = interpolate(frame, [40, 52], [0, 1], { clamp: true });
    const sx = gx + scan * w;
    return `<defs>${clip}</defs>
      <g clip-path="url(#dr-mask-photo)">
        ${forest(gx, gy, w, h)}${f.body}
        <path d="M ${gx} ${gy} h ${w} v ${h} h ${-w} Z ${f.path}" fill-rule="evenodd" fill="#000"
              opacity="${0.45 * found}"/>
        <rect x="${sx - 60 * u}" y="${gy}" width="${60 * u}" height="${h}" fill="${BRASS}" opacity="${0.16 * scanOn}"/>
        <path d="M ${sx} ${gy} v ${h}" stroke="${BRASS}" stroke-width="${3 * u}" opacity="${scanOn}"/>
        <g opacity="${found}">${ants(f.path, 2.2 * u, frame)}</g>
      </g>`;
  }
  // mask: hidden at 15 % of the clip, shown at 50 %, hidden again at 75 %.
  const hide = (a) => interpolate(frame, [a * T, a * T + 10], [0, 1], { clamp: true });
  const hidden = hide(0.15) - hide(0.5) + hide(0.75);
  const state = hidden > 0.5 ? "MASK ON" : frame < 0.15 * T ? "" : "MASK OFF";
  return `<defs>${clip}</defs>
    <g clip-path="url(#dr-mask-photo)">
      ${checker(gx, gy, w, h, 22 * u)}
      <g opacity="${1 - hidden}">${forest(gx, gy, w, h)}</g>${f.body}
    </g>
    <text x="${gx + w - 18 * u}" y="${gy + 40 * u}" text-anchor="end" font-family="'IBM Plex Mono'"
          font-weight="500" font-size="${20 * u}" letter-spacing="${3 * u}" fill="${hidden > 0.5 ? BRASS : PAPER}"
          >${state}</text>`;
}

function layerRow(frame, ctx, u, x, y, w) {
  // A Layers panel row: the photo's thumbnail, then its mask's.
  const t = 64 * u, k = t / 100;
  const thumb = (ox, mask) => {
    const f = figure(k, ox + 0, y + 4 * u);
    return mask
      ? `<rect x="${ox}" y="${y}" width="${t}" height="${t}" fill="#000"/>
         <path d="${f.path}" fill="#FFF"/>`
      : `<g>${forest(ox, y, t, t)}<path d="${f.path}" fill="${CREAM}"/></g>`;
  };
  return `<rect x="${x}" y="${y - 12 * u}" width="${w}" height="${t + 24 * u}" rx="${10 * u}" fill="#000" opacity="0.3"/>
    ${thumb(x + 14 * u, false)}
    <path d="M ${x + 14 * u + t + 9 * u} ${y + t / 2 - 8 * u} v ${16 * u}" stroke="${PAPER}" stroke-opacity="0.5" stroke-width="${2 * u}"/>
    ${thumb(x + 14 * u + t + 18 * u, true)}
    <rect x="${x + 14 * u + t + 18 * u - 3 * u}" y="${y - 3 * u}" width="${t + 6 * u}" height="${t + 6 * u}" fill="none"
          stroke="${BRASS}" stroke-width="${2 * u}"/>
    <text x="${x + 14 * u + t * 2 + 40 * u}" y="${y + t / 2 + 8 * u}" font-family="'Source Sans 3'" font-weight="600"
          font-size="${26 * u}" fill="${PAPER}">Photo + layer mask</text>`;
}

function edgeStage(frame, props, ctx, u, gx, gy, w, h) {
  // A magnified edge: blanket on the left, forest floor on the right, a fringe across it.
  const T = ctx.durationInFrames;
  const edgeX = gx + w * 0.42;
  const band = interpolate(frame, [18, 38], [0, 1], { easing: Easing.outCubic, clamp: true });
  const brushT = interpolate(frame, [42, Math.max(60, T - 50)], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const brushY = gy + h * (0.06 + 0.88 * brushT);
  const radius = w * 0.14 * band;
  let strands = "", stripes = "";
  for (let i = 0; i < 12; i++) {
    const y = gy + h * (0.08 + i * 0.077);
    const reach = w * (0.16 + 0.07 * ((i * 7) % 5) / 4);
    const wave = 10 * u * (i % 2 ? 1 : -1);
    const d = `M ${edgeX - 30 * u} ${y} C ${edgeX + reach * 0.3} ${y + wave} ${edgeX + reach * 0.6} ${y - wave} ${edgeX + reach} ${y + wave * 1.4}`;
    const inside = brushT > 0 && brushY > y ? 1 : 0;
    const lit = Math.min(1, inside * interpolate(brushY - y, [0, 40 * u], [0, 1], { clamp: true }));
    strands += `<path d="${d}" fill="none" stroke="${CREAM}" stroke-width="${7 * u}" stroke-linecap="round"/>
      <path d="${d}" fill="none" stroke="#000" stroke-width="${8 * u}" stroke-linecap="round"
            opacity="${0.55 * (1 - lit)}" clip-path="url(#dr-mask-outside)"/>`;
  }
  for (const y of [0.18, 0.5, 0.82]) {
    stripes += `<rect x="${gx}" y="${gy + h * y}" width="${edgeX - gx}" height="${h * 0.07}" fill="${PINK}" opacity="0.8"/>`;
  }
  const ruleOn = interpolate(frame, [4, 14], [0, 1], { clamp: true });
  return `<defs>
      <clipPath id="dr-mask-photo"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath>
      <clipPath id="dr-mask-outside"><rect x="${edgeX}" y="${gy}" width="${gx + w - edgeX}" height="${h}"/></clipPath>
    </defs>
    <g clip-path="url(#dr-mask-photo)">
      ${forest(gx, gy, w, h)}
      <rect x="${edgeX}" y="${gy}" width="${gx + w - edgeX}" height="${h}" fill="#000" opacity="0.35"/>
      <rect x="${gx}" y="${gy}" width="${edgeX - gx}" height="${h}" fill="${CREAM}"/>${stripes}
      ${strands}
      <rect x="${edgeX - radius}" y="${gy}" width="${radius * 2}" height="${h}" fill="${BRASS}" opacity="${0.16 * band}"/>
      <path d="M ${edgeX - radius} ${gy} v ${h} M ${edgeX + radius} ${gy} v ${h}" stroke="${BRASS}"
            stroke-width="${2 * u}" stroke-dasharray="${8 * u} ${8 * u}" opacity="${band}"/>
      <g opacity="${ruleOn}">${ants(`M ${edgeX} ${gy} V ${gy + h}`, 2.2 * u, frame)}</g>
      <circle cx="${edgeX}" cy="${brushY}" r="${radius * 0.95}" fill="${TEAL}" opacity="${brushT > 0 && brushT < 1 ? 0.35 : 0}"
              stroke="${PAPER}" stroke-width="${2 * u}"/>
    </g>
    <text x="${edgeX + radius + 14 * u}" y="${gy + h - 22 * u}" font-family="'IBM Plex Mono'" font-weight="500"
          font-size="${20 * u}" letter-spacing="${3 * u}" fill="${BRASS}" opacity="${band}">EDGE RADIUS</text>
    <text x="${gx + 18 * u}" y="${gy + h - 22 * u}" font-family="'IBM Plex Mono'" font-weight="500"
          font-size="${20 * u}" letter-spacing="${3 * u}" fill="${INK}" opacity="${band}">SUBJECT</text>`;
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const size = props.size * u, pad = 26 * u, header = 54 * u, footer = 44 * u;
  const x0 = props.x * u, y0 = props.y * u;
  const w = size, h = size * 0.62;
  const rowH = props.stage === "mask" ? 112 * u : 0;
  const boxW = w + pad * 2, boxH = header + h + rowH + footer + pad * 0.5;
  const gx = x0 + pad, gy = y0 + header;
  const fadeIn = props.fade_in ? interpolate(frame, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out
    ? interpolate(frame, [ctx.durationInFrames - 9, ctx.durationInFrames - 1], [1, 0], { clamp: true })
    : 1;
  const picture = props.stage === "edge"
    ? edgeStage(frame, props, ctx, u, gx, gy, w, h)
    : photoStage(frame, props, ctx, u, gx, gy, w, h);
  const row = props.stage === "mask" ? layerRow(frame, ctx, u, gx, gy + h + 34 * u, w) : "";
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${picture}
      <rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3"
            stroke-width="${1.5 * u}"/>
      ${row}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
