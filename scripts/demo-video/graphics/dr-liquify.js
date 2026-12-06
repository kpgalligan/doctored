// A Liquify diagram on dr-mask's card: a drawn plaid (the video's blanket) whose lines bend as
// a brush works on it, in one of three stages.
//   push   — Forward Warp: a brush drags across the plaid and carries the lines it passes along
//            the drag.
//   tools  — four panels in turn: Pucker pulls the lines in, Bloat pushes them out, Twirl turns
//            them about the brush, and Reconstruct eases a twirl back to straight.
//   freeze — a twirl over a plaid whose centre is painted with the Freeze Mask tint: the frozen
//            centre stays straight while the rest turns; beside it the strokes so far run into
//            one Liquify step, the one undo step Apply makes.
// The lines are moved point by point through each tool's own displacement, so what the panels
// draw is the shape of the tool, not a picture of it.
export const meta = { name: "Doctored liquify", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "push", options: ["push", "tools", "freeze"] },
  title:    { type: "string", default: "LIQUIFY" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  // Clip fractions where the narration names each step (the builder's `mark_words`): tools
  // takes four (Pucker, Bloat, Twirl, Reconstruct), freeze two (the preview, Apply).
  marks:    { type: "string", default: "" },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", CORAL = "#F07F6B";
const CLOTH = "#EFE7D6";
// The plaid's lines, as shares of the panel: [position, colour, width share].
const LINES = [[0.1, "#7FA27F", 0.012], [0.27, "#80838F", 0.016], [0.33, "#80838F", 0.016],
  [0.52, "#E2A0A5", 0.034], [0.7, "#80838F", 0.016], [0.76, "#80838F", 0.016], [0.92, "#7FA27F", 0.012]];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'Source Sans 3'" font-weight="600"
    font-size="${size}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function plaid(x, y, w, h, move, id) {
  // The cloth and its lines, every line sampled along its length and each sample moved by
  // `move(px, py)` (panel pixels in, panel pixels out), clipped to the panel. A strong twirl
  // bends a line sharply, so it is sampled finely: 48 samples drew the freeze stage's lines as
  // visible polylines in the first take.
  const steps = 192;
  const line = (points, colour, width) => `<path d="${points.map(([px, py], i) =>
    `${i ? "L" : "M"} ${(x + px).toFixed(1)} ${(y + py).toFixed(1)}`).join(" ")}" fill="none"
    stroke="${colour}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round"/>`;
  let body = "";
  const reach = 0.25;  // lines run past the panel, so a moved edge never shows a gap
  for (const [at, colour, share] of LINES) {
    const v = [], hz = [];
    for (let i = 0; i <= steps; i++) {
      const s = -reach + (1 + 2 * reach) * i / steps;
      v.push(move(at * w, s * h));
      hz.push(move(s * w, at * h));
    }
    body += line(v, colour, share * w) + line(hz, colour, share * h);
  }
  return `<clipPath id="dr-lq-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath>
    <g clip-path="url(#dr-lq-${id})"><rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${CLOTH}"/>${body}</g>`;
}

function frameRect(x, y, w, h, u, opacity = 0.35) {
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}"
    stroke-opacity="${opacity}" stroke-width="${1.5 * u}"/>`;
}

function brush(cx, cy, r, u, opacity) {
  // The workspace's brush outline: dark under light.
  return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="#000" stroke-opacity="${0.5 * opacity}"
      stroke-width="${4 * u}"/>
    <circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="#FFF" stroke-opacity="${opacity}" stroke-width="${1.6 * u}"/>`;
}

// Each tool's displacement about a centre (cx, cy) with brush radius R, at strength k (0…1).
const falloff = (d, R) => Math.exp(-(d * d) / (R * R));
function radial(cx, cy, R, scale) {
  return (px, py) => {
    const dx = px - cx, dy = py - cy, f = 1 + scale * falloff(Math.hypot(dx, dy), R);
    return [cx + dx * f, cy + dy * f];
  };
}
function twirl(cx, cy, R, angle, frozen = 0) {
  // `frozen` is the radius of a frozen disc at the centre: the turn fades to nothing inside it,
  // through a smoothstep, since a linear ramp put a corner in every line at the disc's edge.
  return (px, py) => {
    const dx = px - cx, dy = py - cy, d = Math.hypot(dx, dy);
    const t = frozen > 0 ? Math.min(1, Math.max(0, (d - frozen) / (1.2 * frozen))) : 1;
    const thaw = t * t * (3 - 2 * t);
    const a = angle * falloff(d, R) * thaw, c = Math.cos(a), s = Math.sin(a);
    return [cx + dx * c - dy * s, cy + dx * s + dy * c];
  };
}

function pushStage(frame, ctx, u, gx, gy, w, h) {
  // The brush drags left to right across the middle; every line it has passed is carried along.
  const T = ctx.durationInFrames;
  const p = interpolate(frame, [0.14 * T, 0.62 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const R = 0.16 * h, cy = 0.5 * h, x0 = 0.18 * w, x1 = 0.82 * w, bx = x0 + (x1 - x0) * p;
  const amount = 0.09 * w * Math.min(1, p * 5);
  const sig = (v) => 1 / (1 + Math.exp(-v));
  const move = (px, py) => {
    const along = sig((bx - px) / (0.25 * R)) * sig((px - x0 + 0.5 * R) / (0.25 * R));
    return [px + amount * falloff(py - cy, R) * along, py];
  };
  const shown = p > 0 && p < 1 ? 1 : interpolate(frame, [0.62 * T, 0.7 * T], [1, 0], { clamp: true });
  const arrow = interpolate(frame, [0.66 * T, 0.74 * T], [0, 1], { clamp: true });
  return `${plaid(gx, gy, w, h, move, "push")}${frameRect(gx, gy, w, h, u)}
    ${brush(gx + bx, gy + cy, R, u, frame < 0.1 * T ? 0 : shown)}
    <g opacity="${arrow}">
      <path d="M ${gx + x0} ${gy + cy} L ${gx + x1} ${gy + cy}" stroke="${INK}" stroke-width="${3 * u}"
            stroke-dasharray="${10 * u} ${7 * u}"/>
      <path d="M ${gx + x1 + 4 * u} ${gy + cy} l ${-18 * u} ${-10 * u} l 0 ${20 * u} Z" fill="${INK}"/>
      <rect x="${gx + (x0 + x1) / 2 - 62 * u}" y="${gy + cy - R - 34 * u}" width="${124 * u}" height="${28 * u}"
            rx="${6 * u}" fill="${INK}" opacity="0.85"/>
      ${mono(gx + (x0 + x1) / 2, gy + cy - R - 14 * u, "THE DRAG", 17 * u, PAPER, 1, "middle")}
    </g>`;
}

function toolsStage(frame, ctx, u, gx, gy, w, h, props) {
  // Four panels, each worked in turn as the narration names it; the last undoes a twirl.
  const T = ctx.durationInFrames;
  const gap = 0.035 * w, pw = (w - 3 * gap) / 4, ph = Math.min(h - 70 * u, pw * 1.6);
  const py = gy + (h - ph) / 2 + 16 * u;
  const R = 0.36 * pw, c = pw / 2, m = ph / 2;
  const ramp = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const [mP, mB, mT, mR] = marksOf(props, [0.06, 0.28, 0.5, 0.74]);
  const span = (a, next) => ramp(a, a + Math.max(0.04, Math.min(0.18, next - a - 0.02)));
  const pucker = span(mP, mB), bloat = span(mB, mT), turn = span(mT, mR);
  const undo = 1 - span(mR, 1);
  const panels = [
    ["PUCKER", radial(c, m, R, -0.5 * pucker), pucker],
    ["BLOAT", radial(c, m, R, 0.8 * bloat), bloat],
    ["TWIRL", twirl(c, m, R, 1.7 * turn), turn],
    ["RECONSTRUCT", twirl(c, m, R, 1.7 * undo * turn), turn < 1 ? 0 : 1 - undo],
  ];
  return panels.map(([name, move, k], i) => {
    const px = gx + i * (pw + gap);
    const working = k > 0 && k < 1;
    return `${mono(px + pw / 2, py - 20 * u, name, 17 * u, BRASS, 0.45 + 0.55 * Math.min(1, k * 4), "middle")}
      ${plaid(px, py, pw, ph, move, `t${i}`)}${frameRect(px, py, pw, ph, u)}
      ${brush(px + c, py + m, R * 1.4, u, working ? 0.95 : 0)}`;
  }).join("");
}

function freezeStage(frame, ctx, u, gx, gy, w, h, props) {
  // Left: the frozen centre stays straight while a twirl turns the rest. Right: the strokes run
  // into one Liquify step, the list as the narration says "preview" and the step at "Apply".
  const T = ctx.durationInFrames;
  const pw = 0.56 * w, ph = h, R = 0.42 * ph, cx = pw / 2, cy = ph / 2, frozen = 0.17 * ph;
  const [mList, mApply] = marksOf(props, [0.48, 0.66]);
  const tint = interpolate(frame, [0.04 * T, 0.14 * T], [0, 1], { clamp: true });
  const turnEnd = Math.max(0.3, Math.min(0.46, mList - 0.02));
  const turn = interpolate(frame, [0.16 * T, turnEnd * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const move = twirl(cx, cy, R, 1.25 * turn, frozen);
  const lx = gx + pw + 40 * u, lw = w - pw - 40 * u;
  // The strokes the video's own session keeps (its twirl is undone before Apply).
  const strokes = ["Forward Warp", "Bloat", "Pucker", "Reconstruct", "Freeze Mask"];
  const rowH = 34 * u, top = gy + 34 * u;
  const merge = interpolate(frame, [mApply * T, Math.min(0.96, mApply + 0.1) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const rows = strokes.map((name, i) => {
    const show = interpolate(frame, [(mList + 0.03 * i) * T, (mList + 0.03 + 0.03 * i) * T], [0, 1], { clamp: true });
    return sans(lx + 22 * u, top + 30 * u + i * rowH, name, 24 * u, PAPER, 0.85 * show);
  }).join("");
  const boxY = top + 30 * u + strokes.length * rowH + 30 * u;
  return `${plaid(gx, gy, pw, ph, move, "frz")}
    <circle cx="${gx + cx}" cy="${gy + cy}" r="${frozen}" fill="${CORAL}" opacity="${0.4 * tint}"/>
    ${frameRect(gx, gy, pw, ph, u)}
    ${brush(gx + cx, gy + cy, R * 1.1, u, turn > 0 && turn < 1 ? 0.95 : 0)}
    <g opacity="${tint}">
      <rect x="${gx + cx - 52 * u}" y="${gy + cy + frozen + 8 * u}" width="${104 * u}" height="${28 * u}"
            rx="${6 * u}" fill="${INK}" opacity="0.85"/>
      ${mono(gx + cx, gy + cy + frozen + 28 * u, "FROZEN", 17 * u, CORAL, 1, "middle")}
    </g>
    ${mono(lx, top, "STROKES  ·  PREVIEW", 16 * u, BRASS,
      interpolate(frame, [(mList - 0.02) * T, (mList + 0.02) * T], [0, 1], { clamp: true }))}
    ${rows}
    <g opacity="${merge}">
      <path d="M ${lx + 30 * u} ${boxY - 22 * u} l 0 ${16 * u}" stroke="${BRASS}" stroke-width="${3 * u}"/>
      <path d="M ${lx + 30 * u} ${boxY} l ${-9 * u} ${-12 * u} l ${18 * u} 0 Z" fill="${BRASS}"/>
      <rect x="${lx}" y="${boxY + 8 * u}" width="${lw}" height="${64 * u}" rx="${10 * u}" fill="#1F8564" opacity="0.6"/>
      ${sans(lx + 22 * u, boxY + 48 * u, "Liquify", 28 * u, PAPER)}
      ${mono(lx, boxY + 104 * u, "APPLY  ·  ONE UNDO STEP", 16 * u, PAPER, 0.85)}
      ${mono(lx, boxY + 130 * u, "AT FULL SIZE", 16 * u, PAPER, 0.85)}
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
  const stage = props.stage === "tools" ? toolsStage : props.stage === "freeze" ? freezeStage : pushStage;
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
