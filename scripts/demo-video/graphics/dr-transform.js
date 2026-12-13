// A Free Transform and Warp diagram on dr-mask's card: a drawn print (the video's plaid
// blanket) inside the transform box, in one of three stages.
//   box     — the box and its eight handles around the print. A Shift-drag on a corner scales
//             it with its proportions kept, a drag just outside a corner turns it about its
//             centre, and a drag inside moves it onto the dashed outline where it belongs.
//             `marks` gives the clip fractions of the three drags.
//   distort — a Command-drag pulls one corner at a time onto the dashed quad, then Return
//             commits: the handles go and the session becomes one undo step. `marks` gives the
//             clip fractions of the first pull and of Return.
//   warp    — Layer ▸ Warp's three by three grid of nodes over the print: the centre node moves
//             up and the plaid bends around it, the edges staying put, while the sheet's words
//             beside it count its Move Y down to -100 and mark it (MOVED); then the field is
//             kept with the layer. `marks` gives the clip fractions of the node and of the
//             keeping.
// The print is drawn through each stage's own map (affine, four corners, displacement), so the
// plaid's lines bend exactly as the box or the grid says.
export const meta = { name: "Doctored transform", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "box", options: ["box", "distort", "warp"] },
  title:    { type: "string", default: "FREE TRANSFORM" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  // Clip fractions where the narration names each step (the builder's `mark_words`): box takes
  // three (scale, rotate, move), distort two (the corner pull, Return), warp two (the node, the
  // kept field).
  marks:    { type: "string", default: "" },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const CLOTH = "#EFE7D6";
// The plaid's lines, as shares of the print: [position, colour, width share].
const LINES = [[0.12, "#7FA27F", 0.016], [0.3, "#80838F", 0.022], [0.38, "#80838F", 0.022],
  [0.55, "#E2A0A5", 0.045], [0.72, "#80838F", 0.022], [0.8, "#80838F", 0.022], [0.93, "#7FA27F", 0.016]];
const ASPECT = 0.61;  // the print's width over its height: the notebook page's

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

const lerp = (a, b, t) => a + (b - a) * t;
const lerpPoint = (p, q, t) => [lerp(p[0], q[0], t), lerp(p[1], q[1], t)];

function pathOf(points, close) {
  return points.map(([x, y], i) => `${i ? "L" : "M"} ${x.toFixed(1)} ${y.toFixed(1)}`).join(" ")
    + (close ? " Z" : "");
}

function print(map, unit, id) {
  // The print: its outline and plaid lines sampled in its own (s, t) square and sent through
  // `map(s, t)` to the frame. `unit` is the print's width on screen, for the line widths.
  const n = 64, outline = [];
  for (let i = 0; i < n; i++) outline.push(map(i / n, 0));
  for (let i = 0; i < n; i++) outline.push(map(1, i / n));
  for (let i = 0; i < n; i++) outline.push(map(1 - i / n, 1));
  for (let i = 0; i < n; i++) outline.push(map(0, 1 - i / n));
  const outlinePath = pathOf(outline, true);
  let lines = "";
  for (const [at, colour, share] of LINES) {
    const v = [], hz = [];
    for (let i = 0; i <= n; i++) {
      v.push(map(at, i / n));
      hz.push(map(i / n, at));
    }
    lines += `<path d="${pathOf(v)}" fill="none" stroke="${colour}" stroke-width="${share * unit}"/>`
      + `<path d="${pathOf(hz)}" fill="none" stroke="${colour}" stroke-width="${share * unit / ASPECT}"/>`;
  }
  return `<clipPath id="dr-tf-${id}"><path d="${outlinePath}"/></clipPath>
    <path d="${outlinePath}" fill="${CLOTH}"/>
    <g clip-path="url(#dr-tf-${id})">${lines}</g>
    <path d="${outlinePath}" fill="none" stroke="${PAPER}" stroke-opacity="0.9" stroke-width="${1.6 * unit / 300}"/>`;
}

function handles(map, u, opacity) {
  // The box's eight handles and its centre mark, as the canvas draws them.
  if (opacity <= 0) return "";
  const size = 12 * u;
  let body = "";
  for (const [s, t] of [[0, 0], [0.5, 0], [1, 0], [1, 0.5], [1, 1], [0.5, 1], [0, 1], [0, 0.5]]) {
    const [x, y] = map(s, t);
    body += `<rect x="${x - size / 2}" y="${y - size / 2}" width="${size}" height="${size}" fill="${PAPER}"
      stroke="${INK}" stroke-width="${1.6 * u}"/>`;
  }
  const corners = [map(0, 0), map(1, 0), map(1, 1), map(0, 1)];
  const [cx, cy] = map(0.5, 0.5);
  return `<g opacity="${opacity}">
    <path d="${pathOf(corners, true)}" fill="none" stroke="${PAPER}" stroke-width="${1.4 * u}"/>
    ${body}
    <circle cx="${cx}" cy="${cy}" r="${6 * u}" fill="none" stroke="${PAPER}" stroke-width="${1.6 * u}"/>
    <path d="M ${cx - 10 * u} ${cy} L ${cx + 10 * u} ${cy} M ${cx} ${cy - 10 * u} L ${cx} ${cy + 10 * u}"
          stroke="${PAPER}" stroke-width="${1.2 * u}"/></g>`;
}

function dashed(points, u, opacity = 0.75) {
  return `<path d="${pathOf(points, true)}" fill="none" stroke="${BRASS}" stroke-opacity="${opacity}"
    stroke-width="${2.2 * u}" stroke-dasharray="${9 * u} ${7 * u}"/>`;
}

function pointer(x, y, u, opacity, badge = "") {
  // The arrow, its tip at (x, y), with an optional key badge beside it.
  if (opacity <= 0) return "";
  const s = 1.25 * u;
  const arrow = `M ${x} ${y} l 0 ${22 * s} l ${5.5 * s} ${-5 * s} l ${4 * s} ${9 * s} l ${4 * s} ${-2 * s}
    l ${-4 * s} ${-9 * s} l ${7.5 * s} ${-0.5 * s} Z`;
  const tag = badge ? `<rect x="${x + 18 * u}" y="${y + 18 * u}" width="${(14 + 13 * badge.length) * u}"
      height="${26 * u}" rx="${5 * u}" fill="${PAPER}"/>
    ${mono(x + (25 + 6.5 * badge.length) * u, y + 37 * u, badge, 16 * u, INK, 1, "middle")}` : "";
  return `<g opacity="${opacity}"><path d="${arrow}" fill="#000" stroke="#FFF" stroke-width="${1.4 * u}"
    stroke-linejoin="round"/>${tag}</g>`;
}

function chip(cx, y, text, u, opacity, fill = BRASS) {
  if (opacity <= 0) return "";
  const width = (24 + 11.2 * text.length) * u;
  return `<g opacity="${opacity}"><rect x="${cx - width / 2}" y="${y}" width="${width}" height="${34 * u}"
      rx="${8 * u}" fill="${INK}" stroke="${fill}" stroke-opacity="0.6" stroke-width="${1.4 * u}"/>
    ${mono(cx, y + 23 * u, text, 17 * u, fill, 1, "middle")}</g>`;
}

function affine(cx, cy, w, h, angle) {
  // The print's (s, t) square on a w x h box centred at (cx, cy), turned by `angle` radians.
  const c = Math.cos(angle), s = Math.sin(angle);
  return (ps, pt) => {
    const x = (ps - 0.5) * w, y = (pt - 0.5) * h;
    return [cx + x * c - y * s, cy + x * s + y * c];
  };
}

function quadMap(q) {
  // Four corners (TL, TR, BR, BL), interpolated bilinearly: near enough to the app's
  // projective map for a diagram whose quads stay close to rectangles.
  return (s, t) => lerpPoint(lerpPoint(q[0], q[1], s), lerpPoint(q[3], q[2], s), t);
}

function boxStage(frame, ctx, u, gx, gy, w, h, props) {
  // Scale with the top-left corner pinned, turn about the centre, then move onto the outline.
  const T = ctx.durationInFrames;
  const [mS, mR, mM] = marksOf(props, [0.08, 0.38, 0.66]);
  const ramp = (a) => interpolate(frame, [a * T, Math.min(0.97, a + 0.17) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const sc = ramp(mS), ro = ramp(mR), mv = ramp(mM);
  const H0 = 0.86 * h, W0 = ASPECT * H0, k = lerp(1, 0.6, sc);
  const left = gx + 0.08 * w, top = gy + 0.07 * h;
  const bw = W0 * k, bh = H0 * k;
  const angle = (25 * Math.PI / 180) * ro;
  const start = [left + bw / 2, top + bh / 2];
  const goal = [gx + 0.74 * w, gy + 0.5 * h];
  const [cx, cy] = lerpPoint(start, goal, mv);
  const map = affine(cx, cy, bw, bh, angle);
  const target = affine(goal[0], goal[1], W0 * 0.6, H0 * 0.6, 25 * Math.PI / 180);
  const targetCorners = [target(0, 0), target(1, 0), target(1, 1), target(0, 1)];
  // The hand: on the bottom-right handle while scaling, just outside the top-right corner while
  // turning, in the middle while moving.
  const tr = map(1, 0), br = map(1, 1);
  const outside = [tr[0] + 22 * u * Math.cos(angle - Math.PI / 4), tr[1] + 22 * u * Math.sin(angle - Math.PI / 4)];
  const phase = frame < mR * T ? "scale" : frame < mM * T ? "rotate" : "move";
  const hand = phase === "scale" ? br : phase === "rotate" ? outside : [cx, cy];
  const handOn = interpolate(frame, [(mS - 0.03) * T, mS * T], [0, 1], { clamp: true });
  const ring = phase === "rotate" && ro > 0 && ro < 1 ? `<path d="M ${tr[0] + 34 * u} ${tr[1] - 6 * u}
      A ${40 * u} ${40 * u} 0 0 1 ${tr[0] + 18 * u} ${tr[1] + 34 * u}" fill="none" stroke="${BRASS}"
      stroke-width="${3 * u}"/>` : "";
  const label = phase === "scale" ? "⇧-DRAG A CORNER  ·  SCALE"
    : phase === "rotate" ? "DRAG OUTSIDE A CORNER  ·  ROTATE" : "DRAG INSIDE  ·  MOVE";
  const labelOn = interpolate(frame, [(mS - 0.02) * T, (mS + 0.02) * T], [0, 1], { clamp: true });
  return `${dashed(targetCorners, u, 0.5 + 0.3 * (1 - mv))}
    ${print(map, bw, "box")}${handles(map, u, 1)}${ring}
    ${pointer(hand[0], hand[1], u, handOn, phase === "scale" ? "⇧" : "")}
    ${chip(gx + 0.3 * w, gy + h - 40 * u, label, u, labelOn)}`;
}

function distortStage(frame, ctx, u, gx, gy, w, h, props) {
  // Each corner in turn is pulled onto the dashed quad, then Return commits.
  const T = ctx.durationInFrames;
  const [mC, mRet] = marksOf(props, [0.1, 0.7]);
  const H0 = 0.74 * h, W0 = ASPECT * H0 * 1.25, cx = gx + 0.5 * w, cy = gy + 0.46 * h;
  const box = [[cx - W0 / 2, cy - H0 / 2], [cx + W0 / 2, cy - H0 / 2], [cx + W0 / 2, cy + H0 / 2],
    [cx - W0 / 2, cy + H0 / 2]];
  const goal = [[cx - 0.36 * W0, cy - 0.52 * H0], [cx + 0.42 * W0, cy - 0.4 * H0],
    [cx + 0.62 * W0, cy + 0.5 * H0], [cx - 0.6 * W0, cy + 0.44 * H0]];
  const span = Math.max(0.08, Math.min(0.13, (mRet - mC - 0.04) / 4));
  const pulls = [0, 1, 2, 3].map((i) => interpolate(frame, [(mC + i * span) * T, (mC + (i + 0.8) * span) * T],
    [0, 1], { easing: Easing.inOutCubic, clamp: true }));
  const quad = box.map((p, i) => lerpPoint(p, goal[i], pulls[i]));
  const active = pulls.findIndex((p) => p < 1);
  const committed = interpolate(frame, [mRet * T, (mRet + 0.04) * T], [0, 1], { clamp: true });
  const hand = active >= 0 ? quad[active] : quad[3];
  const handOn = interpolate(frame, [(mC - 0.03) * T, mC * T], [0, 1], { clamp: true }) * (1 - committed);
  return `${dashed(goal, u, 0.75 * (1 - committed))}
    ${print(quadMap(quad), W0, "distort")}${handles(quadMap(quad), u, 1 - committed)}
    ${pointer(hand[0], hand[1], u, handOn, "⌘")}
    ${chip(gx + 0.5 * w, gy + h - 40 * u, "⌘-DRAG  ·  ONE CORNER ALONE", u,
      interpolate(frame, [(mC - 0.02) * T, (mC + 0.02) * T], [0, 1], { clamp: true }) * (1 - committed))}
    ${chip(gx + 0.5 * w, gy + h - 40 * u, "RETURN  ·  ONE UNDO STEP", u, committed, PAPER)}`;
}

function warpStage(frame, ctx, u, gx, gy, w, h, props) {
  // A 3 x 3 grid of nodes over the print; the centre node rises and the plaid bends with it.
  const T = ctx.durationInFrames;
  const [mN, mK] = marksOf(props, [0.12, 0.62]);
  const H0 = 0.86 * h, W0 = ASPECT * H0 * 1.3, left = gx + 0.12 * w, top = gy + 0.07 * h;
  const pick = interpolate(frame, [(mN - 0.02) * T, (mN + 0.03) * T], [0, 1], { clamp: true });
  const lift = interpolate(frame, [(mN + 0.06) * T, (mN + 0.26) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const rise = 0.17 * H0 * lift;
  // The centre node's displacement, eased to zero at the edges (whose nodes stay put).
  const bump = (z) => { const a = Math.max(0, 1 - Math.abs(2 * z - 1)); return a * a * (3 - 2 * a); };
  const map = (s, t) => [left + s * W0, top + t * H0 - rise * bump(s) * bump(t)];
  let grid = "";
  for (const at of [0, 0.5, 1]) {
    const v = [], hz = [];
    for (let i = 0; i <= 48; i++) { v.push(map(at, i / 48)); hz.push(map(i / 48, at)); }
    grid += `<path d="${pathOf(v)}" fill="none" stroke="${INK}" stroke-opacity="0.75" stroke-width="${2 * u}"/>`
      + `<path d="${pathOf(hz)}" fill="none" stroke="${INK}" stroke-opacity="0.75" stroke-width="${2 * u}"/>`;
  }
  let nodes = "";
  for (const t of [0, 0.5, 1]) {
    for (const s of [0, 0.5, 1]) {
      const [x, y] = map(s, t), centre = s === 0.5 && t === 0.5;
      nodes += `<circle cx="${x}" cy="${y}" r="${(centre ? 9 : 6) * u}" fill="${centre ? BRASS : PAPER}"
        stroke="${INK}" stroke-width="${1.8 * u}" opacity="${centre ? 0.6 + 0.4 * pick : 0.9}"/>`;
    }
  }
  const [nx, ny] = map(0.5, 0.5);
  const tx = left + W0 + 46 * u;
  const kept = interpolate(frame, [mK * T, (mK + 0.04) * T], [0, 1], { clamp: true });
  return `${print(map, W0, "warp")}${grid}${nodes}
    <circle cx="${nx}" cy="${ny}" r="${18 * u}" fill="none" stroke="${BRASS}" stroke-width="${2.4 * u}"
            opacity="${pick}"/>
    <g opacity="${pick}">
      ${mono(tx, gy + 0.2 * h, "NODE", 16 * u, BRASS)}
      ${mono(tx, gy + 0.2 * h + 34 * u, `ROW 2, COLUMN 2${lift > 0 ? " (MOVED)" : ""}`, 22 * u, PAPER)}
      ${mono(tx, gy + 0.2 * h + 92 * u, "MOVE X   0", 22 * u, PAPER, 0.7)}
      ${mono(tx, gy + 0.2 * h + 126 * u, `MOVE Y   ${lift > 0 ? "-" + Math.round(100 * lift) : "0"}`, 22 * u, BRASS)}
    </g>
    <g opacity="${kept}">
      ${mono(tx, gy + 0.68 * h, "KEPT WITH THE LAYER", 16 * u, BRASS)}
      ${mono(tx, gy + 0.68 * h + 34 * u, "REOPEN  ·  REMOVE  ·  BAKE", 20 * u, PAPER)}
    </g>`;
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
  const stage = props.stage === "distort" ? distortStage : props.stage === "warp" ? warpStage : boxStage;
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
