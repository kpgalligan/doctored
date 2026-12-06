// A Remove tool diagram on dr-mask's card: a drawn road through dunes with a wind turbine,
// in one of three stages.
//   paint — a translucent blue stroke is brushed over the turbine, and when it lets go the
//           turbine is gone and the sky runs on behind it.
//   model — the square around the stroke (at least twice its size) goes to the inpainting
//           model on the Mac at 512 px, and only the painted area comes back changed.
//   hold  — with Remove after each stroke off, three strokes wait in blue until the check
//           mark applies them together, as one undo step; Mode is Model or Content-Aware.
export const meta = { name: "Doctored remove", durationInFrames: 240 };

export const schema = {
  stage:    { type: "enum", default: "paint", options: ["paint", "model", "hold"] },
  title:    { type: "string", default: "REMOVE" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 560 },
  y:        { type: "number", default: 150 },
  size:     { type: "number", default: 800, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564";
// The Remove tool's held-stroke colour: system blue at half alpha (RemoveSession.draw).
const BLUE = "#0A84FF";
// The turbine, as shares of the picture: its hub, blade length and tower foot.
const HUB = { x: 0.36, y: 0.3 }, BLADE = 0.16, FOOT = 0.66;
// Upper right, lower right and left, as the photo's big turbine stands.
const ANGLES = [-43, 71, 192];

function scene(x, y, w, h, id) {
  // Sky, far dunes, the near sand and a curving road.
  return `
    <defs><linearGradient id="dr-rm-sky-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#2F6FC0"/><stop offset="1" stop-color="#9CC8EC"/></linearGradient></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-rm-sky-${id})"/>
    <path d="M ${x} ${y + 0.66 * h} C ${x + 0.3 * w} ${y + 0.64 * h} ${x + 0.55 * w} ${y + 0.6 * h} ${x + 0.75 * w} ${y + 0.56 * h}
             C ${x + 0.88 * w} ${y + 0.54 * h} ${x + 0.95 * w} ${y + 0.56 * h} ${x + w} ${y + 0.58 * h}
             L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="#E6DCC6"/>
    <path d="M ${x} ${y + 0.74 * h} C ${x + 0.4 * w} ${y + 0.7 * h} ${x + 0.7 * w} ${y + 0.7 * h} ${x + w} ${y + 0.72 * h}
             L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="#F4F1EA"/>
    <path d="M ${x + 0.18 * w} ${y + h} C ${x + 0.34 * w} ${y + 0.84 * h} ${x + 0.55 * w} ${y + 0.76 * h} ${x + 0.9 * w} ${y + 0.73 * h}
             L ${x + w} ${y + 0.735 * h} L ${x + w} ${y + 0.78 * h} C ${x + 0.75 * w} ${y + 0.8 * h} ${x + 0.6 * w} ${y + 0.88 * h}
             ${x + 0.52 * w} ${y + h} Z" fill="#30353B"/>`;
}

function turbine(x, y, w, h, opacity = 1) {
  const hx = x + HUB.x * w, hy = y + HUB.y * h, r = BLADE * w;
  let blades = "";
  for (const a of ANGLES) {
    const t = (a * Math.PI) / 180;
    blades += `<path d="M ${hx} ${hy} L ${hx + r * Math.cos(t)} ${hy + r * Math.sin(t)}" stroke="#FFF"
      stroke-width="${0.011 * w}" stroke-linecap="round"/>`;
  }
  return `<g opacity="${opacity}">
    <path d="M ${hx} ${hy} L ${hx} ${y + FOOT * h}" stroke="#F4F6F8" stroke-width="${0.014 * w}"/>
    ${blades}<circle cx="${hx}" cy="${hy}" r="${0.01 * w}" fill="#DDE2E6"/></g>`;
}

function strokePoints(x, y, w, h) {
  // One stroke over the turbine: each blade out and back, then down the tower.
  const hx = x + HUB.x * w, hy = y + HUB.y * h, r = (BLADE + 0.01) * w;
  const tip = (a) => [hx + r * Math.cos((a * Math.PI) / 180), hy + r * Math.sin((a * Math.PI) / 180)];
  return [tip(ANGLES[0]), [hx, hy], tip(ANGLES[1]), [hx, hy], tip(ANGLES[2]), [hx, hy], [hx, y + (FOOT + 0.02) * h]];
}

function polyline(points, share, w, opacity) {
  // The points as a round-capped line drawn to `share` of its length.
  let length = 0;
  for (let i = 1; i < points.length; i++) {
    length += Math.hypot(points[i][0] - points[i - 1][0], points[i][1] - points[i - 1][1]);
  }
  const d = points.map((p, i) => `${i ? "L" : "M"} ${p[0]} ${p[1]}`).join(" ");
  return `<path d="${d}" fill="none" stroke="${BLUE}" stroke-opacity="${opacity}" stroke-width="${0.04 * w}"
    stroke-linecap="round" stroke-linejoin="round" stroke-dasharray="${length * share} ${length + 1}"/>`;
}

function photo(gx, gy, w, h, id, body) {
  return `<defs><clipPath id="dr-rm-photo-${id}"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath></defs>
    <g clip-path="url(#dr-rm-photo-${id})">${scene(gx, gy, w, h, id)}${body}</g>
    <rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="1.5"/>`;
}

function label(x, y, text, u, fill = BRASS, size = 17, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size * u}" letter-spacing="${2 * u}" fill="${fill}">${escapeXml(text)}</text>`;
}

function paintStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const draw = interpolate(frame, [0.08 * T, 0.46 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const gone = interpolate(frame, [0.52 * T, 0.62 * T], [0, 1], { easing: Easing.outCubic, clamp: true });
  const points = strokePoints(gx, gy, w, h);
  return photo(gx, gy, w, h, "p", `${turbine(gx, gy, w, h, 1 - gone)}
    ${draw > 0 ? polyline(points, draw, w, 0.5 * (1 - gone)) : ""}`)
    + `<g opacity="${gone}">${label(gx + w - 20 * u, gy + 40 * u, "GONE", u, PAPER, 20, "end")}</g>`;
}

function modelStage(frame, props, ctx, u, gx, gy, w, h) {
  // The photo on the left, the model on the right; the square travels out and back.
  const T = ctx.durationInFrames;
  const pw = w * 0.5, ph = pw * 0.7, px = gx, py = gy + (h - ph) / 2;
  const hx = px + HUB.x * pw, hy = py + HUB.y * ph;
  const side = Math.min(ph, (BLADE * 2 + 0.06) * pw * 1.6);
  const crop = { x: hx - side / 2, y: Math.max(py, hy - side * 0.45), w: side, h: side };
  const cropOn = interpolate(frame, [0.06 * T, 0.16 * T], [0, 1], { clamp: true });
  const go = interpolate(frame, [0.2 * T, 0.4 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const back = interpolate(frame, [0.6 * T, 0.8 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const filled = back >= 1 ? 1 : 0;
  const qx = gx + w * 0.66, qw = w * 0.34, qy = gy + 40 * u, qh = h - 80 * u;
  const busy = interpolate(frame, [0.42 * T, 0.46 * T, 0.54 * T, 0.58 * T], [0, 1, 1, 0], { clamp: true });
  const pulse = 1 - 0.4 * busy * (0.5 + 0.5 * Math.cos(frame / 4));
  // The travelling square: out to the model card, back onto the photo.
  const cw = qw * 0.5, cx0 = crop.x, cy0 = crop.y, cx1 = qx + (qw - cw) / 2, cy1 = qy + 70 * u;
  const t = back > 0 ? 1 - back : go;
  const sx = cx0 + (cx1 - cx0) * t, sy = cy0 + (cy1 - cy0) * t, ss = side + (cw - side) * t;
  const travelling = go > 0 && back < 1;
  const square = `<rect x="${sx}" y="${sy}" width="${ss}" height="${ss}" fill="#6FA6DC" opacity="0.9"/>
    <rect x="${sx}" y="${sy}" width="${ss}" height="${ss}" fill="none" stroke="${BRASS}" stroke-width="${2.5 * u}"/>`;
  return photo(px, py, pw, ph, "m", `${turbine(px, py, pw, ph, 1 - filled)}
      ${polyline(strokePoints(px, py, pw, ph), 1, pw, 0.5 * (1 - filled))}
      <rect x="${crop.x}" y="${crop.y}" width="${crop.w}" height="${crop.h}" fill="${BRASS}" opacity="${0.14 * cropOn * (1 - filled)}"/>
      <rect x="${crop.x}" y="${crop.y}" width="${crop.w}" height="${crop.h}" fill="none" stroke="${BRASS}"
            stroke-width="${2.5 * u}" stroke-dasharray="${8 * u} ${6 * u}" opacity="${cropOn * (1 - filled)}"/>`)
    + `<rect x="${qx}" y="${qy}" width="${qw}" height="${qh}" rx="${14 * u}" fill="${TEAL}" opacity="${0.55 * pulse}"/>
    ${label(qx + qw / 2, qy + 36 * u, "INPAINTING MODEL", u, PAPER, 15, "middle")}
    ${label(qx + qw / 2, qy + 70 * u + cw + 40 * u, "512 × 512", u, BRASS, 22, "middle")}
    ${label(qx + qw / 2, qy + qh - 24 * u, "ON YOUR MAC", u, PAPER, 15, "middle")}
    <rect x="${cx1}" y="${cy1}" width="${cw}" height="${cw}" fill="none" stroke="${PAPER}" stroke-opacity="0.35"
          stroke-width="${1.5 * u}" stroke-dasharray="${5 * u} ${5 * u}"/>
    <path d="M ${px + pw + 16 * u} ${gy + h / 2} H ${qx - 16 * u}" stroke="${PAPER}" stroke-opacity="${0.25 * cropOn}"
          stroke-width="${2 * u}" stroke-dasharray="${6 * u} ${8 * u}"/>
    ${travelling ? square : ""}
    <g opacity="${filled}">${label(px, py + ph + 34 * u, "ONLY THE PAINTED AREA CHANGES", u, PAPER, 15)}</g>`;
}

function optionsBar(x, y, w, u, pressed, held) {
  // The Remove tool's options: Mode, the unchecked box, and the check mark and cross.
  const hgt = 52 * u, cy = y + hgt / 2 + 7 * u, mid = y + hgt / 2;
  const pill = (px, text, on, width) => `<rect x="${px}" y="${y + 9 * u}" width="${width}" height="${hgt - 18 * u}" rx="${6 * u}"
      fill="${on ? TEAL : "#000"}" opacity="${on ? 0.85 : 0.3}"/>
    <text x="${px + width / 2}" y="${cy}" text-anchor="middle" font-family="'Source Sans 3'" font-weight="600"
      font-size="${19 * u}" fill="${PAPER}" opacity="${on ? 1 : 0.6}">${text}</text>`;
  // The check mark and the cross are drawn, not typed, so no font needs the glyphs.
  const bw = 48 * u, bx = x + w - 2 * bw - 22 * u, by = y + 8 * u, bh = hgt - 16 * u;
  const button = (left, fill, glyph) => `<rect x="${left}" y="${by}" width="${bw}" height="${bh}" rx="${6 * u}"
      fill="${fill}" opacity="${held ? 0.95 : 0.35}"/>
    <path d="${glyph(left + bw / 2)}" fill="none" stroke="${INK}" stroke-width="${3 * u}" stroke-linecap="round"
      stroke-linejoin="round" opacity="${held ? 1 : 0.5}"/>`;
  const check = (cx) => `M ${cx - 9 * u} ${mid} L ${cx - 3 * u} ${mid + 6 * u} L ${cx + 9 * u} ${mid - 7 * u}`;
  const cross = (cx) => `M ${cx - 7 * u} ${mid - 7 * u} L ${cx + 7 * u} ${mid + 7 * u} M ${cx + 7 * u} ${mid - 7 * u}
    L ${cx - 7 * u} ${mid + 7 * u}`;
  return `<rect x="${x}" y="${y}" width="${w}" height="${hgt}" rx="${10 * u}" fill="#000" opacity="0.35"/>
    ${label(x + 16 * u, cy - 1 * u, "MODE", u, PAPER, 14)}
    ${pill(x + 92 * u, "Model", true, 84 * u)}${pill(x + 184 * u, "Content-Aware", false, 144 * u)}
    <rect x="${x + 352 * u}" y="${mid - 10 * u}" width="${20 * u}" height="${20 * u}" rx="${4 * u}" fill="none"
          stroke="${PAPER}" stroke-width="${1.8 * u}"/>
    <text x="${x + 382 * u}" y="${cy}" font-family="'Source Sans 3'" font-weight="600" font-size="${19 * u}"
          fill="${PAPER}">Remove after each stroke</text>
    ${button(bx, pressed ? BRASS : PAPER, check)}${button(bx + bw + 8 * u, PAPER, cross)}`;
}

function holdStage(frame, props, ctx, u, gx, gy, w, h) {
  // Three strokes held one after another, then the check mark applies them together.
  const T = ctx.durationInFrames;
  const barH = 52 * u, ph = h - barH - 14 * u;
  const hx = gx + HUB.x * w, hy = gy + HUB.y * ph, r = (BLADE + 0.01) * w;
  const tip = (a) => [hx + r * Math.cos((a * Math.PI) / 180), hy + r * Math.sin((a * Math.PI) / 180)];
  const strokes = [
    [[hx, hy], [hx, gy + (FOOT + 0.02) * ph]],
    [tip(ANGLES[2]), [hx, hy], tip(ANGLES[0])],
    [[hx, hy], tip(ANGLES[1])],
  ];
  const windows = [[0.06, 0.18], [0.22, 0.36], [0.4, 0.5]];
  const press = frame >= 0.6 * T && frame < 0.64 * T;
  const gone = interpolate(frame, [0.63 * T, 0.72 * T], [0, 1], { easing: Easing.outCubic, clamp: true });
  const held = frame >= 0.18 * T && gone < 1;
  let lines = "";
  strokes.forEach((points, i) => {
    const share = interpolate(frame, [windows[i][0] * T, windows[i][1] * T], [0, 1], { clamp: true });
    if (share > 0) lines += polyline(points, share, w, 0.5 * (1 - gone));
  });
  return photo(gx, gy, w, ph, "h", `${turbine(gx, gy, w, ph, 1 - gone)}${lines}`)
    + optionsBar(gx, gy + ph + 14 * u, w, u, press, held)
    + `<g opacity="${gone}">${label(gx + w - 20 * u, gy + 40 * u, "ONE UNDO STEP", u, PAPER, 20, "end")}</g>`;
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
  const stage = props.stage === "model" ? modelStage : props.stage === "hold" ? holdStage : paintStage;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frame, props, ctx, u, gx, gy, w, h)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
