// A retouching diagram on dr-curve's card: a drawn grey harbour, in one of three stages.
//   spot  — a brush paints over a small boat; a ring around the stroke lights up (what the
//           Spot Healing Brush fills from) and the boat is gone; then a click takes a bird.
//   clone — a crosshair marks the source left of a ferry (an Option-click), and the brush
//           paints over the ferry: under the stroke the hills from the source come through,
//           the same offset away, so the horizon carries straight on.
//   which — two columns: what each brush is for, each over a small picture of it at work
//           (dust dabbed out of the sky; a ferry painted over from the hills).
export const meta = { name: "Doctored heal", durationInFrames: 210 };

export const schema = {
  stage:    { type: "enum", default: "spot", options: ["spot", "clone", "which"] },
  title:    { type: "string", default: "SPOT HEALING BRUSH" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 560 },
  y:        { type: "number", default: 150 },
  size:     { type: "number", default: 800, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564", EMBER = "#F4653F";
const MINT = "#5FC2A0";  // TEAL lifted for text on the dark card
const HORIZON = 0.40;  // the horizon's height in the picture, as a share from the top

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// The harbour in the box (x, y, w, h): haze, a ridge of hills on the left of the horizon, a
// low far shore on the right and choppy water. `id` keeps two copies' gradients apart.
function harbour(x, y, w, h, id) {
  const hy = y + h * HORIZON;
  // A long low ridge, nearly level, running on behind the ferry, so a copy of it from the
  // left carries on without a step: the first cut's gentle bumps left a 3 px notch at each
  // edge of the copied band.
  const ridge = `M ${x - w * 0.3} ${hy} L ${x - w * 0.3} ${hy - h * 0.064}
    C ${x + w * 0.02} ${hy - h * 0.066} ${x + w * 0.12} ${hy - h * 0.063} ${x + w * 0.24} ${hy - h * 0.065}
    C ${x + w * 0.36} ${hy - h * 0.066} ${x + w * 0.48} ${hy - h * 0.064} ${x + w * 0.62} ${hy - h * 0.065}
    C ${x + w * 0.70} ${hy - h * 0.066} ${x + w * 0.75} ${hy - h * 0.064} ${x + w * 0.80} ${hy - h * 0.065}
    C ${x + w * 0.88} ${hy - h * 0.066} ${x + w * 0.92} ${hy - h * 0.05} ${x + w * 0.98} ${hy} Z`;
  let waves = "";
  for (let row = 0; row < 11; row++) {
    const t = (row + 1) / 11, wy = hy + h * (1 - HORIZON) * t * t * 0.98;
    const len = w * (0.02 + 0.05 * t), sw = h * (0.002 + 0.007 * t);
    for (let i = 0; i < 9; i++) {
      const wx = x + w * (((i * 37 + row * 53) % 100) / 100) - len / 2;
      waves += `<path d="M ${wx} ${wy} q ${len / 2} ${-sw * 2.2} ${len} 0" fill="none" stroke="#B6CBD2"
        stroke-width="${sw}" stroke-linecap="round" opacity="0.45"/>`;
    }
  }
  return `<defs>
      <linearGradient id="dr-heal-sky-${id}" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#8E979C"/><stop offset="1" stop-color="#B7BEC1"/></linearGradient>
      <linearGradient id="dr-heal-sea-${id}" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#58737D"/><stop offset="1" stop-color="#29434E"/></linearGradient>
    </defs>
    <rect x="${x - w * 0.3}" y="${y}" width="${w * 1.6}" height="${hy - y}" fill="url(#dr-heal-sky-${id})"/>
    <path d="${ridge}" fill="#7A868C"/>
    <rect x="${x + w * 0.9}" y="${hy - h * 0.014}" width="${w * 0.5}" height="${h * 0.014}" fill="#808A8F"/>
    <rect x="${x - w * 0.3}" y="${hy}" width="${w * 1.6}" height="${y + h - hy}" fill="url(#dr-heal-sea-${id})"/>
    ${waves}`;
}

function brush(cx, cy, r, u, opacity = 1) {
  return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="#000" stroke-opacity="0.5"
      stroke-width="${3.5 * u}" opacity="${opacity}"/>
    <circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${PAPER}" stroke-width="${1.6 * u}"
      opacity="${opacity}"/>`;
}

// A point `t` (0–1) of the way along a polyline, by length.
function along(points, t) {
  let total = 0;
  const lengths = [0];
  for (let i = 1; i < points.length; i++) {
    total += Math.hypot(points[i][0] - points[i - 1][0], points[i][1] - points[i - 1][1]);
    lengths.push(total);
  }
  const want = total * t;
  for (let i = 1; i < points.length; i++) {
    if (lengths[i] >= want) {
      const f = lengths[i] > lengths[i - 1] ? (want - lengths[i - 1]) / (lengths[i] - lengths[i - 1]) : 1;
      const [ax, ay] = points[i - 1], [bx, by] = points[i];
      return { at: [ax + (bx - ax) * f, ay + (by - ay) * f], done: [...points.slice(0, i), [ax + (bx - ax) * f, ay + (by - ay) * f]] };
    }
  }
  return { at: points[points.length - 1], done: points };
}

const line = (pts) => pts.map(([x, y], i) => `${i ? "L" : "M"} ${x} ${y}`).join(" ");

function spotStage(frame, ctx, u, gx, gy, w, h) {
  const hy = gy + h * HORIZON, r = w * 0.045;
  const bx = gx + w * 0.26, bw = w * 0.075;
  const stroke = [[bx - w * 0.01, hy - h * 0.012], [bx + bw + w * 0.035, hy - h * 0.006]];
  const paint = interpolate(frame, [18, 54], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const pathNow = along(stroke, paint);
  const healed = interpolate(frame, [64, 78], [0, 1], { clamp: true });
  const ring = interpolate(frame, [54, 62], [0, 1], { clamp: true }) * (1 - interpolate(frame, [84, 96], [0, 1], { clamp: true }));
  const bird = [gx + w * 0.7, gy + h * 0.15];
  const toBird = interpolate(frame, [100, 116], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const click = interpolate(frame, [118, 130], [0, 1], { clamp: true });
  const birdGone = interpolate(frame, [124, 136], [0, 1], { clamp: true });
  const end = stroke[1];
  const cx = toBird > 0 ? end[0] + (bird[0] - end[0]) * toBird : pathNow.at[0];
  const cy = toBird > 0 ? end[1] + (bird[1] - end[1]) * toBird : pathNow.at[1];
  const brushOn = interpolate(frame, [10, 18], [0, 1], { clamp: true });
  const ringPad = w * 0.035;
  const [sx0, sy0] = stroke[0], [sx1, sy1] = stroke[1];
  return `<defs><clipPath id="dr-heal-photo"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath></defs>
    <g clip-path="url(#dr-heal-photo)">
      ${harbour(gx, gy, w, h, "s")}
      <g opacity="${1 - healed}">
        <rect x="${bx}" y="${hy - h * 0.026}" width="${bw}" height="${h * 0.02}" rx="${2 * u}" fill="#E8ECEC"/>
        <rect x="${bx + bw * 0.2}" y="${hy - h * 0.04}" width="${bw * 0.45}" height="${h * 0.016}" fill="#D2D8DA"/>
        <rect x="${bx - bw * 0.05}" y="${hy - h * 0.008}" width="${bw * 1.1}" height="${h * 0.01}" fill="#30444C"/>
        <path d="M ${bx + bw} ${hy - h * 0.004} l ${w * 0.05} ${h * 0.006}" stroke="#E8ECEC" stroke-width="${3 * u}"
              stroke-linecap="round" opacity="0.8"/>
      </g>
      <path d="${line(pathNow.done)}" fill="none" stroke="${PAPER}" stroke-width="${r * 2}" stroke-linecap="round"
            opacity="${paint > 0 ? 0.42 * (1 - healed) : 0}"/>
      <rect x="${sx0 - r - ringPad}" y="${Math.min(sy0, sy1) - r - ringPad}" width="${sx1 - sx0 + 2 * (r + ringPad)}"
            height="${Math.abs(sy1 - sy0) + 2 * (r + ringPad)}" rx="${r + ringPad}" fill="none" stroke="${TEAL}"
            stroke-width="${ringPad * 0.55}" stroke-opacity="${0.6 * ring}"/>
      <g opacity="${1 - birdGone}">
        <path d="M ${bird[0] - 9 * u} ${bird[1] - 4 * u} q ${5 * u} ${-2 * u} ${9 * u} ${4 * u} q ${4 * u} ${-6 * u} ${9 * u} ${-4 * u}"
              fill="none" stroke="#3A4448" stroke-width="${2.4 * u}" stroke-linecap="round"/>
      </g>
      <circle cx="${bird[0]}" cy="${bird[1]}" r="${r * (0.6 + click)}" fill="none" stroke="${BRASS}"
              stroke-width="${3 * u}" opacity="${click > 0 && click < 1 ? 1 - click : 0}"/>
      ${brush(cx, cy, r, u, brushOn)}
    </g>
    ${mono((sx0 + sx1) / 2, sy1 + r + ringPad * 1.3 + 30 * u, "FILLED FROM AROUND IT", 17 * u, PAPER, ring, "middle")}`;
}

function ferry(fx, hy, fw, fh, u) {
  return `<g>
    <path d="M ${fx + fw * 0.25} ${hy - fh} v ${-fh * 0.35} M ${fx + fw * 0.62} ${hy - fh} v ${-fh * 0.42}"
          stroke="#2D3236" stroke-width="${2 * u}"/>
    <rect x="${fx + fw * 0.12}" y="${hy - fh * 1.0}" width="${fw * 0.3}" height="${fh * 0.22}" fill="#E6EBEC"/>
    <rect x="${fx + fw * 0.45}" y="${hy - fh * 1.06}" width="${fw * 0.14}" height="${fh * 0.2}" fill="#2F5E86"/>
    <rect x="${fx}" y="${hy - fh * 0.8}" width="${fw}" height="${fh * 0.88}" fill="${EMBER}"/>
    <rect x="${fx}" y="${hy - fh * 0.62}" width="${fw}" height="${fh * 0.1}" fill="#3B2A26"/>
    <rect x="${fx}" y="${hy - fh * 0.36}" width="${fw}" height="${fh * 0.08}" fill="#3B2A26"/>
    <rect x="${fx}" y="${hy + fh * 0.02}" width="${fw}" height="${fh * 0.06}" fill="#1F2B30"/></g>`;
}

function cloneStage(frame, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames, hy = gy + h * HORIZON, r = w * 0.05;
  const fx = gx + w * 0.55, fw = w * 0.15, fh = h * 0.13;
  const dx = w * 0.27;  // the source is this far left of where the brush paints
  const left = fx - w * 0.01, right = fx + fw + w * 0.01;
  const rows = [hy + h * 0.005, hy - fh * 0.45, hy - fh * 0.95];
  const pts = [[right, rows[0]], [left, rows[0]], [left, rows[1]], [right, rows[1]], [right, rows[2]], [left, rows[2]]];
  const source = [pts[0][0] - dx, pts[0][1]];
  const pick = interpolate(frame, [14, 22], [0, 1], { clamp: true });
  const toStart = interpolate(frame, [30, 44], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const paint = interpolate(frame, [48, Math.max(90, T - 56)], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const now = along(pts, paint);
  const [bx, by] = paint > 0 ? now.at
    : [source[0] + (pts[0][0] - source[0]) * toStart, source[1] + (pts[0][1] - source[1]) * toStart];
  const mark = paint > 0 ? [bx - dx, by] : source;
  const ring = 7 * u;
  const cross = `<circle cx="${mark[0]}" cy="${mark[1]}" r="${ring}" fill="none" stroke="#000" stroke-opacity="0.5" stroke-width="${3 * u}"/>
    <circle cx="${mark[0]}" cy="${mark[1]}" r="${ring}" fill="none" stroke="${PAPER}" stroke-width="${1.4 * u}"/>
    <path d="M ${mark[0] - ring * 1.9} ${mark[1]} h ${ring * 0.9} M ${mark[0] + ring} ${mark[1]} h ${ring * 0.9}
             M ${mark[0]} ${mark[1] - ring * 1.9} v ${ring * 0.9} M ${mark[0]} ${mark[1] + ring} v ${ring * 0.9}"
          stroke="${PAPER}" stroke-width="${1.4 * u}"/>`;
  const pulse = interpolate(frame, [14, 30], [0, 1], { clamp: true });
  const offsetOn = interpolate(frame, [40, 50], [0, 1], { clamp: true }) * (1 - interpolate(frame, [T - 30, T - 20], [0, 1], { clamp: true }));
  return `<defs>
      <clipPath id="dr-heal-photo"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath>
      <mask id="dr-heal-paint" maskUnits="userSpaceOnUse" x="${gx}" y="${gy}" width="${w}" height="${h}">
        <path d="${paint > 0 ? line(now.done) : "M 0 0"}" fill="none" stroke="#FFF" stroke-width="${r * 2}"
              stroke-linecap="round" stroke-linejoin="round"/>
      </mask>
    </defs>
    <g clip-path="url(#dr-heal-photo)">
      ${harbour(gx, gy, w, h, "c")}
      ${ferry(fx, hy, fw, fh, u)}
      <g mask="url(#dr-heal-paint)"><g transform="translate(${dx} 0)">${harbour(gx, gy, w, h, "copy")}</g></g>
      <circle cx="${source[0]}" cy="${source[1]}" r="${r * (0.4 + pulse)}" fill="none" stroke="${BRASS}"
              stroke-width="${3 * u}" opacity="${pulse > 0 && pulse < 1 ? 1 - pulse : 0}"/>
      <path d="M ${mark[0] + ring * 2} ${mark[1]} L ${bx - r} ${by}" stroke="${BRASS}" stroke-width="${2 * u}"
            stroke-dasharray="${6 * u} ${6 * u}" opacity="${offsetOn}"/>
      <g opacity="${pick}">${cross}</g>
      ${brush(bx, by, r, u, toStart > 0 ? 1 : 0)}
    </g>
    ${mono(source[0], hy + h * 0.16, "SOURCE", 17 * u, BRASS, pick * (1 - offsetOn), "middle")}
    ${mono((mark[0] + bx) / 2, by - r - 16 * u, "THE SAME OFFSET", 17 * u, PAPER, offsetOn, "middle")}`;
}

// The crosshair the Clone Stamp shows at its source, ring radius `ring`.
function crosshair(mx, my, ring, u) {
  return `<circle cx="${mx}" cy="${my}" r="${ring}" fill="none" stroke="#000" stroke-opacity="0.5" stroke-width="${3 * u}"/>
    <circle cx="${mx}" cy="${my}" r="${ring}" fill="none" stroke="${PAPER}" stroke-width="${1.4 * u}"/>
    <path d="M ${mx - ring * 1.9} ${my} h ${ring * 0.9} M ${mx + ring} ${my} h ${ring * 0.9}
             M ${mx} ${my - ring * 1.9} v ${ring * 0.9} M ${mx} ${my + ring} v ${ring * 0.9}"
          stroke="${PAPER}" stroke-width="${1.4 * u}"/>`;
}

// The Spot Healing column's picture: the brush dabs three specks of dust out of the sky.
function specksThumb(frame, at, u, tx, ty, tw, th) {
  const specks = [[0.22, 0.2], [0.5, 0.12], [0.76, 0.24]].map(([a, b]) => [tx + tw * a, ty + th * b]);
  const r = tw * 0.045;
  let dots = "";
  let [cx, cy] = [tx + tw * 0.08, ty + th * 0.3];
  specks.forEach(([sx, sy], i) => {
    const start = at + 24 + i * 16;
    const arrive = interpolate(frame, [start, start + 9], [0, 1], { easing: Easing.inOutCubic, clamp: true });
    if (arrive > 0) { cx += (sx - cx) * arrive; cy += (sy - cy) * arrive; }
    const gone = interpolate(frame, [start + 9, start + 14], [0, 1], { clamp: true });
    dots += `<circle cx="${sx}" cy="${sy}" r="${3.2 * u}" fill="#2E3438" opacity="${1 - gone}"/>`;
  });
  const on = interpolate(frame, [at + 16, at + 24], [0, 1], { clamp: true });
  return `<defs><clipPath id="dr-heal-which-s"><rect x="${tx}" y="${ty}" width="${tw}" height="${th}" rx="${6 * u}"/></clipPath></defs>
    <g clip-path="url(#dr-heal-which-s)">${harbour(tx, ty, tw, th, "ws")}${dots}${brush(cx, cy, r, u, on)}</g>`;
}

// The Clone Stamp column's picture: a crosshair on the hills, and the brush paints a ferry
// over with them, the same offset away.
function ferryThumb(frame, at, u, tx, ty, tw, th) {
  const hy = ty + th * HORIZON, r = tw * 0.06;
  const fx = tx + tw * 0.58, fw = tw * 0.17, fh = th * 0.16, dx = tw * 0.32;
  const left = fx - tw * 0.01, right = fx + fw + tw * 0.01;
  const pts = [[right, hy + th * 0.01], [left, hy + th * 0.01], [left, hy - fh * 0.55],
    [right, hy - fh * 0.55], [right, hy - fh * 1.05], [left, hy - fh * 1.05]];
  const paint = interpolate(frame, [at + 30, at + 78], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const now = along(pts, paint);
  const [bx, by] = paint > 0 ? now.at : pts[0];
  const on = interpolate(frame, [at + 18, at + 26], [0, 1], { clamp: true });
  return `<defs>
      <clipPath id="dr-heal-which-c"><rect x="${tx}" y="${ty}" width="${tw}" height="${th}" rx="${6 * u}"/></clipPath>
      <mask id="dr-heal-which-paint" maskUnits="userSpaceOnUse" x="${tx}" y="${ty}" width="${tw}" height="${th}">
        <path d="${paint > 0 ? line(now.done) : "M 0 0"}" fill="none" stroke="#FFF" stroke-width="${r * 2}"
              stroke-linecap="round" stroke-linejoin="round"/>
      </mask>
    </defs>
    <g clip-path="url(#dr-heal-which-c)">
      ${harbour(tx, ty, tw, th, "wc")}
      ${ferry(fx, hy, fw, fh, u)}
      <g mask="url(#dr-heal-which-paint)"><g transform="translate(${dx} 0)">${harbour(tx, ty, tw, th, "wcopy")}</g></g>
      <g opacity="${on}">${crosshair(bx - dx, by, 6 * u, u)}</g>
      ${brush(bx, by, r, u, on)}
    </g>`;
}

function whichStage(frame, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const column = (x, title, lines, at, color, thumb) => {
    const on = interpolate(frame, [at, at + 10], [0, 1], { clamp: true });
    let body = `<rect x="${x}" y="${gy + 18 * u}" width="${w * 0.47}" height="${h - 36 * u}" rx="${12 * u}"
        fill="#FFF" opacity="${0.05 * on}"/>
      ${mono(x + 26 * u, gy + 70 * u, title, 22 * u, color, on)}`;
    lines.forEach((text, i) => {
      const o = interpolate(frame, [at + 12 + i * 10, at + 22 + i * 10], [0, 1], { clamp: true });
      const ly = gy + 150 * u + i * 80 * u;
      body += `<circle cx="${x + 36 * u}" cy="${ly - 9 * u}" r="${5 * u}" fill="${color}" opacity="${o}"/>
        <text x="${x + 56 * u}" y="${ly}" font-family="'Source Sans 3'" font-weight="600" font-size="${27 * u}"
              fill="${PAPER}" opacity="${o}">${escapeXml(text)}</text>`;
    });
    // Below the lines, a small picture of the brush at work fills the column's lower half.
    const tx = x + 26 * u, ty = gy + 352 * u, tw = w * 0.47 - 52 * u, th = h - 36 * u - 352 * u;
    const shown = interpolate(frame, [at + 10, at + 20], [0, 1], { clamp: true });
    body += `<g opacity="${shown}">${thumb(frame, at, u, tx, ty, tw, th)}
      <rect x="${tx}" y="${ty}" width="${tw}" height="${th}" rx="${6 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.25" stroke-width="${1.2 * u}"/></g>`;
    return body;
  };
  return column(gx, "SPOT HEALING BRUSH", ["Small spots, dust, specks", "Nothing to pick first",
    "Blends into the light around it"], 8, BRASS, specksThumb)
    + column(gx + w * 0.53, "CLONE STAMP", ["Bigger things", "You pick the source",
    "Copies exactly: lines carry on"], Math.round(T * 0.42), MINT, ferryThumb);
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
  const picture = props.stage === "clone" ? cloneStage(frame, ctx, u, gx, gy, w, h)
    : props.stage === "which" ? whichStage(frame, ctx, u, gx, gy, w, h)
    : spotStage(frame, ctx, u, gx, gy, w, h);
  const frameRect = props.stage === "which" ? "" : `<rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="none"
      stroke="${PAPER}" stroke-opacity="0.3" stroke-width="${1.5 * u}"/>`;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${picture}
      ${frameRect}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
