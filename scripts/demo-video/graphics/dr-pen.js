// A Pen and Paths diagram on dr-mask's card: a drawn cup on its saucer (the video's photo, from
// above and to the front) and the path the Pen lays round it, in one of three stages.
//   gestures — a click places a corner (a square, no handles); a press and drag places a smooth
//              anchor, its two handles pulled out in line, and the segment into it bends as
//              the handle moves. `marks` gives the clip fractions of the click and the drag.
//   close    — the path runs round the cup; a click on the first anchor closes it, the Paths
//              panel lists it as Work Path, and a name typed over it saves it. `marks` gives the
//              clip fractions of the closing click and of the name.
//   select   — Make Selection's dashed-circle button and its sheet (Feather Radius, Anti-
//              aliased, Apply); then the path becomes marching ants and the outside dims.
//              `marks` gives the clip fractions of the button and of the selection.
// The path is the story's own (stories/paths_pen.py GESTURES), drawn with the canvas's marks:
// a white line on a dark halo, square anchors, handle stems with round tips.
export const meta = { name: "Doctored pen", durationInFrames: 240 };

export const schema = {
  stage:    { type: "enum", default: "gestures", options: ["gestures", "close", "select"] },
  title:    { type: "string", default: "PEN TOOL" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  // Clip fractions where the narration names each step (the builder's `mark_words`): two for
  // every stage.
  marks:    { type: "string", default: "" },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const CREAM = "#E9D2B0", LATTE = "#C98A4E", CUP = "#22160F", WOOD = "#5A2E1C";

// The Pen's anchors round the cup in the photo's pixels (5000 x 3334): point, in, out.
const ANCHORS = [
  [[1600, 696], [1210, 696], [1990, 696]],
  [[2298, 1068], [2298, 956], [2298, 1180]],
  [[2366, 1188], [2366, 1188], [2366, 1188]],
  [[2628, 1600], [2628, 1300], [2628, 1900]],
  [[1600, 2272], [2157, 2272], [1043, 2272]],
  [[604, 1692], [604, 2018], [604, 1366]],
  [[905, 1240], [905, 1240], [905, 1240]],
  [[886, 1100], [886, 1220], [886, 980]],
];
const VIEW = [470, 560, 2780, 2400];  // the photo's pixels the cup is drawn from

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, weight = 500) {
  return `<text x="${x}" y="${y}" font-family="'Source Sans 3'" font-weight="${weight}" font-size="${size}"
    fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

const lerp = (a, b, t) => a + (b - a) * t;
const lerpPoint = (p, q, t) => [lerp(p[0], q[0], t), lerp(p[1], q[1], t)];
const f = (n) => n.toFixed(1);

function frameOf(gx, gy, w, h) {
  // The photo's pixels to the frame: the cup fills the left 60 % of the card's picture.
  const k = Math.min(0.6 * w / (VIEW[2] - VIEW[0]), h / (VIEW[3] - VIEW[1]));
  const ox = gx + 0.02 * w, oy = gy + (h - (VIEW[3] - VIEW[1]) * k) / 2;
  return { k, map: ([x, y]) => [ox + (x - VIEW[0]) * k, oy + (y - VIEW[1]) * k] };
}

function cup(m, k, u, dim = 0) {
  // The drawn photo: counter, saucer with its cream edge, the cup's body, rim, latte and
  // handle. `dim` greys what lies outside the path (the select stage).
  const P = (x, y) => m([x, y]).map(f).join(" ");
  const [sx, sy] = m([1616, 1690]), [rx, ry] = m([1592, 1082]);
  const [vx0, vy0] = m([VIEW[0], VIEW[1]]), [vx1, vy1] = m([VIEW[2], VIEW[3]]);
  return `<rect x="${vx0}" y="${vy0}" width="${vx1 - vx0}" height="${vy1 - vy0}" rx="${10 * u}" fill="${WOOD}"/>
    <ellipse cx="${sx}" cy="${sy}" rx="${1006 * k}" ry="${576 * k}" fill="${CUP}" stroke="${CREAM}"
      stroke-width="${30 * k}"/>
    <path d="M ${P(886, 1100)} C ${P(900, 1640)} ${P(1250, 1900)} ${P(1600, 1900)}
      C ${P(1950, 1900)} ${P(2290, 1640)} ${P(2298, 1068)} Z" fill="#2E1D13"/>
    <path d="M ${P(2290, 840)} C ${P(2560, 760)} ${P(2560, 1180)} ${P(2340, 1200)}" fill="none"
      stroke="${CUP}" stroke-width="${70 * k}" stroke-linecap="round"/>
    <ellipse cx="${rx}" cy="${ry}" rx="${706 * k}" ry="${386 * k}" fill="${CREAM}"/>
    <ellipse cx="${rx}" cy="${ry + 10 * k}" rx="${640 * k}" ry="${326 * k}" fill="${LATTE}"/>
    <path d="M ${P(1600, 1250)} C ${P(1450, 1100)} ${P(1520, 920)} ${P(1640, 880)}
      C ${P(1660, 1000)} ${P(1700, 1120)} ${P(1600, 1250)} Z" fill="${CREAM}" opacity="0.85"/>
    ${dim > 0 ? `<rect x="${vx0}" y="${vy0}" width="${vx1 - vx0}" height="${vy1 - vy0}" rx="${10 * u}"
      fill="#000" opacity="${0.45 * dim}" mask="url(#dr-pen-outside)"/>` : ""}`;
}

function segments(points, count, closed) {
  // The path through the first `count` anchors (points: [[p, in, out], ...] in the frame).
  let d = "";
  for (let i = 0; i < count; i++) {
    const [p] = points[i];
    if (i === 0) { d += `M ${f(p[0])} ${f(p[1])}`; continue; }
    const prev = points[i - 1];
    d += ` C ${f(prev[2][0])} ${f(prev[2][1])} ${f(points[i][1][0])} ${f(points[i][1][1])} ${f(p[0])} ${f(p[1])}`;
  }
  if (closed && count === points.length) {
    const last = points[count - 1], first = points[0];
    d += ` C ${f(last[2][0])} ${f(last[2][1])} ${f(first[1][0])} ${f(first[1][1])} ${f(first[0][0])} ${f(first[0][1])} Z`;
  }
  return d;
}

function pathMarks(points, count, closed, u, handlesOn = 1, filledLast = true) {
  // The canvas's marks: the line on its halo, each handle's stem and tip, each anchor's square.
  if (count < 1) return "";
  const d = segments(points, count, closed);
  let stems = "", tips = "", squares = "";
  for (let i = 0; i < count; i++) {
    const [p, a, b] = points[i];
    for (const q of [a, b]) {
      if (Math.hypot(q[0] - p[0], q[1] - p[1]) < 0.5) continue;
      stems += `M ${f(p[0])} ${f(p[1])} L ${f(q[0])} ${f(q[1])} `;
      tips += `<circle cx="${f(q[0])}" cy="${f(q[1])}" r="${5 * u}" fill="${PAPER}" stroke="${INK}" stroke-width="${1.4 * u}"/>`;
    }
    const s = 11 * u, last = filledLast && !closed && i === count - 1;
    squares += `<rect x="${f(p[0] - s / 2)}" y="${f(p[1] - s / 2)}" width="${s}" height="${s}"
      fill="${last ? INK : PAPER}" stroke="${last ? PAPER : INK}" stroke-width="${1.5 * u}"/>`;
  }
  return `<path d="${d}" fill="none" stroke="#000" stroke-opacity="0.8" stroke-width="${5.5 * u}" stroke-linecap="round"/>
    <path d="${d}" fill="none" stroke="${PAPER}" stroke-width="${2.2 * u}" stroke-linecap="round"/>
    <g opacity="${handlesOn}"><path d="${stems}" fill="none" stroke="#000" stroke-opacity="0.8" stroke-width="${4 * u}"/>
    <path d="${stems}" fill="none" stroke="${PAPER}" stroke-width="${1.6 * u}"/>${tips}</g>${squares}`;
}

function pointer(x, y, u, opacity, press = 0) {
  // The arrow, its tip at (x, y); `press` draws a ring round the tip.
  if (opacity <= 0) return "";
  const s = 1.25 * u;
  const arrow = `M ${x} ${y} l 0 ${22 * s} l ${5.5 * s} ${-5 * s} l ${4 * s} ${9 * s} l ${4 * s} ${-2 * s}
    l ${-4 * s} ${-9 * s} l ${7.5 * s} ${-0.5 * s} Z`;
  const ring = press > 0 ? `<circle cx="${x}" cy="${y}" r="${(10 + 14 * press) * u}" fill="none"
    stroke="${BRASS}" stroke-width="${2.4 * u}" opacity="${1 - press * 0.6}"/>` : "";
  return `<g opacity="${opacity}">${ring}<path d="${arrow}" fill="#000" stroke="#FFF" stroke-width="${1.4 * u}"
    stroke-linejoin="round"/></g>`;
}

function chip(cx, y, text, u, opacity, fill = BRASS) {
  if (opacity <= 0) return "";
  const width = (28 + 13 * text.length) * u;
  return `<g opacity="${opacity}"><rect x="${cx - width / 2}" y="${y}" width="${width}" height="${34 * u}"
      rx="${8 * u}" fill="${INK}" stroke="${fill}" stroke-opacity="0.6" stroke-width="${1.4 * u}"/>
    ${mono(cx, y + 23 * u, text, 17 * u, fill, 1, "middle")}</g>`;
}

function framed(m) {
  return ANCHORS.map(([p, a, b]) => [m(p), m(a), m(b)]);
}

function gesturesStage(frame, ctx, u, gx, gy, w, h, props) {
  // A click at the saucer's back edge (a corner), then a press at its right end dragged down.
  const T = ctx.durationInFrames;
  const [mC, mD] = marksOf(props, [0.12, 0.45]);
  const { k, map } = frameOf(gx, gy, w, h);
  const all = framed(map);
  const clickAt = all[2][0], dragAt = all[3][0], dragTo = all[3][2];
  const clicked = interpolate(frame, [mC * T, (mC + 0.03) * T], [0, 1], { clamp: true });
  const pulled = interpolate(frame, [(mD + 0.04) * T, (mD + 0.3) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const pressed = frame >= mD * T;
  // The path so far: the rim's two anchors, then the corner, then the dragged anchor.
  const points = all.slice(0, 2).concat(clicked > 0 ? [all[2]] : []);
  if (pressed) {
    const out = lerpPoint(dragAt, dragTo, pulled);
    points.push([dragAt, [2 * dragAt[0] - out[0], 2 * dragAt[1] - out[1]], out]);
  }
  const travel = interpolate(frame, [(mC - 0.1) * T, mC * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const toDrag = interpolate(frame, [(mD - 0.1) * T, mD * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const start = [clickAt[0] + 60 * u, clickAt[1] - 70 * u];
  let hand = lerpPoint(start, clickAt, travel);
  if (frame >= (mD - 0.1) * T) hand = pressed ? lerpPoint(dragAt, dragTo, pulled) : lerpPoint(clickAt, dragAt, toDrag);
  const ripple = interpolate(frame, [mC * T, (mC + 0.08) * T], [0, 1], { clamp: true });
  const tx = gx + 0.66 * w;
  const cornerOn = interpolate(frame, [mC * T, (mC + 0.04) * T], [0, 1], { clamp: true });
  const curveOn = interpolate(frame, [mD * T, (mD + 0.04) * T], [0, 1], { clamp: true });
  return `${cup(map, k, u)}${pathMarks(points, points.length, false, u)}
    ${pointer(hand[0], hand[1], u, travel, frame >= mC * T && frame < (mC + 0.08) * T ? ripple : 0)}
    <g opacity="${cornerOn}">${mono(tx, gy + 0.18 * h, "CLICK", 18 * u, BRASS)}
      ${sans(tx, gy + 0.18 * h + 36 * u, "a corner:", 24 * u, PAPER)}
      ${sans(tx, gy + 0.18 * h + 66 * u, "no handles", 24 * u, PAPER, 0.7)}</g>
    <g opacity="${curveOn}">${mono(tx, gy + 0.52 * h, "PRESS AND DRAG", 18 * u, BRASS)}
      ${sans(tx, gy + 0.52 * h + 36 * u, "a smooth anchor:", 24 * u, PAPER)}
      ${sans(tx, gy + 0.52 * h + 66 * u, "two handles in line,", 24 * u, PAPER, 0.7)}
      ${sans(tx, gy + 0.52 * h + 96 * u, "the line bends", 24 * u, PAPER, 0.7)}</g>`;
}

function closeStage(frame, ctx, u, gx, gy, w, h, props) {
  // The last anchor is down; a click on the first closes the path; the panel row is renamed.
  const T = ctx.durationInFrames;
  const [mC, mN] = marksOf(props, [0.15, 0.6]);
  const { k, map } = frameOf(gx, gy, w, h);
  const all = framed(map);
  const closed = frame >= mC * T;
  const first = all[0][0], last = all[7][0];
  const travel = interpolate(frame, [(mC - 0.12) * T, mC * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const hand = lerpPoint([last[0] + 20 * u, last[1] - 30 * u], first, travel);
  const ripple = interpolate(frame, [mC * T, (mC + 0.08) * T], [0, 1], { clamp: true });
  const aim = !closed ? `<circle cx="${first[0]}" cy="${first[1]}" r="${14 * u}" fill="none" stroke="${BRASS}"
      stroke-width="${2.4 * u}" opacity="${travel}"/>` : "";
  // The Paths panel: one row, a thumbnail of the outline, its name and meta line.
  const px = gx + 0.66 * w, py = gy + 0.16 * h, pw = 0.32 * w, rowH = 64 * u;
  const listed = interpolate(frame, [(mC + 0.04) * T, (mC + 0.1) * T], [0, 1], { clamp: true });
  const typed = interpolate(frame, [mN * T, (mN + 0.12) * T], [0, 3], { clamp: true });
  const name = frame < mN * T ? "Work Path" : "Cup".slice(0, Math.max(1, Math.ceil(typed)));
  const meta = frame < (mN + 0.14) * T ? "work path · 8 anchors" : "path · 8 anchors";
  const editing = frame >= mN * T && frame < (mN + 0.14) * T;
  const thumb = 44 * u, tk = thumb / (VIEW[2] - VIEW[0]);
  const tmap = ([x, y]) => [px + 12 * u + (x - VIEW[0]) * tk, py + 52 * u + 10 * u + (y - VIEW[1]) * tk];
  const tpath = segments(ANCHORS.map(([p, a, b]) => [tmap(p), tmap(a), tmap(b)]), 8, true);
  return `${cup(map, k, u)}${pathMarks(all, 8, closed, u, closed ? 0.35 : 1, !closed)}${aim}
    ${pointer(hand[0], hand[1], u, 1, closed && ripple < 1 ? ripple : 0)}
    <g opacity="${0.4 + 0.6 * listed}">
      <rect x="${px}" y="${py}" width="${pw}" height="${0.62 * h}" rx="${10 * u}" fill="#1B2620"
        stroke="${PAPER}" stroke-opacity="0.18" stroke-width="${1.2 * u}"/>
      ${mono(px + 14 * u, py + 30 * u, "PATHS", 15 * u, BRASS)}
      <g opacity="${listed}">
        <rect x="${px + 6 * u}" y="${py + 48 * u}" width="${pw - 12 * u}" height="${rowH}" rx="${6 * u}"
          fill="${BRASS}" fill-opacity="0.16"/>
        <rect x="${px + 12 * u}" y="${py + 58 * u}" width="${thumb}" height="${thumb}" rx="${4 * u}" fill="${INK}"
          stroke="${PAPER}" stroke-opacity="0.3"/>
        <path d="${tpath}" fill="none" stroke="${PAPER}" stroke-width="${1.4 * u}"/>
        ${editing ? `<rect x="${px + 64 * u}" y="${py + 56 * u}" width="${130 * u}" height="${28 * u}" rx="${3 * u}"
          fill="${INK}" stroke="${BRASS}" stroke-width="${1.4 * u}"/>` : ""}
        ${sans(px + 70 * u, py + 77 * u, name, 21 * u, PAPER, 1, 600)}
        ${mono(px + 70 * u, py + 100 * u, meta, 12 * u, PAPER, 0.6)}
      </g>
      ${mono(px + pw - 14 * u, py + 0.62 * h - 16 * u, "1 path", 12 * u, PAPER, 0.5 * listed, "end")}
    </g>
    ${chip(gx + 0.31 * w, gy + h - 40 * u, closed ? "CLOSED  ·  WORK PATH" : "CLICK THE FIRST ANCHOR", u, 1)}`;
}

function selectStage(frame, ctx, u, gx, gy, w, h, props) {
  // The dashed-circle button opens Make selection; Apply turns the path into ants.
  const T = ctx.durationInFrames;
  const [mB, mS] = marksOf(props, [0.12, 0.55]);
  const { k, map } = frameOf(gx, gy, w, h);
  const all = framed(map);
  const d = segments(all, 8, true);
  const selected = frame >= mS * T;
  const dim = interpolate(frame, [mS * T, (mS + 0.06) * T], [0, 1], { clamp: true });
  const [vx0, vy0] = map([VIEW[0], VIEW[1]]), [vx1, vy1] = map([VIEW[2], VIEW[3]]);
  const outside = `<mask id="dr-pen-outside"><rect x="${vx0}" y="${vy0}" width="${vx1 - vx0}" height="${vy1 - vy0}"
      fill="#FFF"/><path d="${d}" fill="#000"/></mask>`;
  const march = (frame * 1.2) % (16 * u);
  const ants = selected ? `<path d="${d}" fill="none" stroke="#FFF" stroke-width="${2 * u}"/>
    <path d="${d}" fill="none" stroke="#000" stroke-width="${2 * u}" stroke-dasharray="${8 * u} ${8 * u}"
      stroke-dashoffset="${march}"/>` : pathMarks(all, 8, true, u, 0.35, false);
  // The panel's footer and the sheet.
  const px = gx + 0.66 * w, py = gy + 0.08 * h, pw = 0.32 * w;
  const press = interpolate(frame, [mB * T, (mB + 0.05) * T], [0, 1], { clamp: true });
  const sheetOn = interpolate(frame, [(mB + 0.04) * T, (mB + 0.1) * T], [0, 1], { clamp: true })
    * (1 - interpolate(frame, [(mS - 0.02) * T, (mS + 0.03) * T], [0, 1], { clamp: true }));
  // The footer's six buttons, drawn: fill, stroke, make selection (the dashed circle), work
  // path, vector mask, delete.
  const r = 8 * u, line = `stroke="${PAPER}" stroke-width="${1.8 * u}"`;
  const icons = [
    (x, y) => `<circle cx="${x}" cy="${y}" r="${r}" fill="${PAPER}"/>`,
    (x, y) => `<circle cx="${x}" cy="${y}" r="${r}" fill="none" ${line}/>`,
    (x, y) => `<circle cx="${x}" cy="${y}" r="${r}" fill="none" ${line} stroke-dasharray="${3 * u} ${2.6 * u}"/>`,
    (x, y) => `<path d="M ${x - r} ${y + 3 * u} C ${x - 4 * u} ${y - 10 * u} ${x + 1 * u} ${y + 10 * u} ${x + r} ${y - 3 * u}"
      fill="none" ${line}/>`,
    (x, y) => `<rect x="${x - r}" y="${y - r}" width="${2 * r}" height="${2 * r}" rx="${2 * u}" fill="none" ${line}/>
      <circle cx="${x}" cy="${y}" r="${4.5 * u}" fill="${PAPER}"/>`,
    (x, y) => `<path d="M ${x - 6 * u} ${y - 6 * u} L ${x + 6 * u} ${y + 6 * u} M ${x + 6 * u} ${y - 6 * u}
      L ${x - 6 * u} ${y + 6 * u}" ${line}/>`,
  ];
  let footer = "";
  icons.forEach((icon, i) => {
    const x = px + 26 * u + i * 40 * u, y = py + 28 * u, hot = i === 2;
    footer += `${hot ? `<rect x="${x - 17 * u}" y="${y - 17 * u}" width="${34 * u}" height="${34 * u}" rx="${6 * u}"
      fill="${BRASS}" fill-opacity="${0.15 + 0.45 * press}" stroke="${BRASS}" stroke-width="${1.6 * u}"/>` : ""}
      <g opacity="${hot ? 1 : 0.45}">${icon(x, y)}</g>`;
  });
  const sy = py + 0.22 * h;
  const sheet = `<g opacity="${sheetOn}">
      <rect x="${px}" y="${sy}" width="${pw}" height="${0.5 * h}" rx="${10 * u}" fill="#1B2620"
        stroke="${PAPER}" stroke-opacity="0.25" stroke-width="${1.2 * u}"/>
      ${sans(px + 18 * u, sy + 38 * u, "Make selection", 22 * u, PAPER, 1, 600)}
      ${sans(px + 18 * u, sy + 84 * u, "Feather Radius", 17 * u, PAPER, 0.75)}
      <rect x="${px + 170 * u}" y="${sy + 64 * u}" width="${60 * u}" height="${28 * u}" rx="${4 * u}" fill="${INK}"
        stroke="${PAPER}" stroke-opacity="0.35"/>
      ${mono(px + 182 * u, sy + 84 * u, "0", 16 * u, PAPER)}${mono(px + 238 * u, sy + 84 * u, "px", 13 * u, PAPER, 0.6)}
      <rect x="${px + 18 * u}" y="${sy + 108 * u}" width="${18 * u}" height="${18 * u}" rx="${3 * u}" fill="${BRASS}"/>
      ${sans(px + 46 * u, sy + 123 * u, "Anti-aliased", 17 * u, PAPER, 0.75)}
      <rect x="${px + pw - 104 * u}" y="${sy + 0.5 * h - 52 * u}" width="${86 * u}" height="${34 * u}" rx="${6 * u}"
        fill="${BRASS}"/>
      ${sans(px + pw - 82 * u, sy + 0.5 * h - 29 * u, "Apply", 17 * u, INK, 1, 600)}
    </g>`;
  const after = interpolate(frame, [(mS + 0.04) * T, (mS + 0.1) * T], [0, 1], { clamp: true });
  return `<defs>${outside}</defs>${cup(map, k, u, dim)}${ants}
    <rect x="${px}" y="${py}" width="${pw}" height="${56 * u}" rx="${8 * u}" fill="#1B2620"
      stroke="${PAPER}" stroke-opacity="0.18" stroke-width="${1.2 * u}"/>${footer}${sheet}
    <g opacity="${after}">${mono(px, py + 0.3 * h, "THE PATH'S FILL", 18 * u, BRASS)}
      ${sans(px, py + 0.3 * h + 36 * u, "is the selection:", 24 * u, PAPER)}
      ${sans(px, py + 0.3 * h + 66 * u, "a mask, a fill,", 24 * u, PAPER, 0.7)}
      ${sans(px, py + 0.3 * h + 96 * u, "an adjustment", 24 * u, PAPER, 0.7)}</g>
    ${chip(gx + 0.31 * w, gy + h - 40 * u, selected ? "SELECTION FROM THE PATH" : "MAKE SELECTION FROM PATH…", u,
      interpolate(frame, [(mB - 0.02) * T, (mB + 0.02) * T], [0, 1], { clamp: true }))}`;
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
  const stage = props.stage === "close" ? closeStage : props.stage === "select" ? selectStage : gesturesStage;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
