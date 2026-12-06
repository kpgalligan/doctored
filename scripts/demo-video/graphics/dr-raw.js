// A camera-RAW diagram on dr-mask's card: a drawn room lit by a lamp at night, in one of three
// stages.
//   range   — the same frame as a RAW file and as a JPEG. Exposure comes down on both: the RAW's
//             lampshade and bright wall get their detail back, while the JPEG's clipped white
//             only turns flat grey. Then the RAW's white balance swings from cool to warm, while
//             the JPEG's is fixed.
//   develop — camera data, three develop settings (white balance, exposure, shadows) and the
//             picture they make: each slider moves in turn and the picture follows, then all
//             three move again to a second development of the same data.
//   layer   — a Layers panel row for the RAW layer opens to show what the layer keeps: the camera
//             file itself, its develop settings and the 16-bit development; a loop from the
//             settings back to the pixels is labelled DEVELOP AGAIN, and the document's save
//             carries all three.
export const meta = { name: "Doctored RAW develop", durationInFrames: 300 };

export const schema = {
  stage:    { type: "enum", default: "range", options: ["range", "develop", "layer"] },
  title:    { type: "string", default: "CAMERA RAW" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", GREEN = "#1F8564";

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1) {
  return `<text x="${x}" y="${y}" font-family="'Source Sans 3'" font-weight="600" font-size="${size}"
    fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function frameRect(x, y, w, h, u, opacity = 0.35) {
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}"
    stroke-opacity="${opacity}" stroke-width="${1.5 * u}"/>`;
}

// The room: a wall, a lampshade glowing at the top right, a framed print, a table and a dark
// floor. `look` = {exposure: -1…1 (0 as shot), warm: 0 cool … 1 warm, shadows: 0…1 lift,
// detail: 0…1 how much of the shade's pleats and the wall's light survive, clip: 0…1 how flat
// and white the brightest part is}.
function room(x, y, w, h, id, look) {
  const P = (fx, fy) => `${x + fx * w} ${y + fy * h}`;
  const shade = `M ${P(0.58, 0.16)} L ${P(0.76, 0.16)} L ${P(0.82, 0.38)} L ${P(0.52, 0.38)} Z`;
  let pleats = "";
  for (let i = 1; i < 9; i++) {
    const t = i / 9;
    pleats += `<path d="M ${P(0.58 + 0.18 * t, 0.16)} L ${P(0.52 + 0.3 * t, 0.38)}" stroke="#B9A88C"
      stroke-width="${0.004 * w}" opacity="${0.75 * look.detail}"/>`;
  }
  const lift = 0.45 * look.shadows;
  const dark = Math.max(0, -look.exposure) * 0.55, bright = Math.max(0, look.exposure) * 0.35;
  const warm = look.warm;
  return `<defs>
      <radialGradient id="dr-rw-glow-${id}" cx="${0.67}" cy="${0.3}" r="0.55">
        <stop offset="0" stop-color="#FFFFFF" stop-opacity="${0.9 - 0.5 * look.detail}"/>
        <stop offset="0.35" stop-color="#F4F1EA" stop-opacity="${0.5 - 0.25 * look.detail}"/>
        <stop offset="1" stop-color="#F4F1EA" stop-opacity="0"/></radialGradient>
      <linearGradient id="dr-rw-wall-${id}" x1="0" y1="0" x2="1" y2="0">
        <stop offset="0" stop-color="#8E918F"/><stop offset="1" stop-color="#C9CBC8"/></linearGradient>
      <clipPath id="dr-rw-c-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath>
    </defs>
    <g clip-path="url(#dr-rw-c-${id})">
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-rw-wall-${id})"/>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-rw-glow-${id})"/>
      <rect x="${x + 0.12 * w}" y="${y + 0.2 * h}" width="${0.2 * w}" height="${0.26 * h}" fill="#6F5B47"/>
      <rect x="${x + 0.135 * w}" y="${y + 0.22 * h}" width="${0.17 * w}" height="${0.22 * h}" fill="#E6E2D8"/>
      ${[0, 1, 2, 3].map((r) => `<rect x="${x + 0.16 * w}" y="${y + (0.25 + r * 0.045) * h}" width="${0.12 * w}"
        height="${0.012 * h}" fill="#8C8578" opacity="0.8"/>`).join("")}
      <path d="M ${P(0.67, 0.38)} L ${P(0.67, 0.5)} L ${P(0.9, 0.5)}" stroke="#77736B" stroke-width="${0.008 * w}" fill="none"/>
      <path d="${shade}" fill="#F7F1E4"/>${pleats}
      <path d="${shade}" fill="#FFFFFF" opacity="${look.clip}"/>
      <rect x="${x}" y="${y + 0.62 * h}" width="${w}" height="${0.38 * h}" fill="#3A2C22"/>
      <path d="M ${P(0.05, 0.66)} L ${P(0.7, 0.66)} L ${P(0.62, 0.74)} L ${P(0.0, 0.74)} Z" fill="#7A4E2C"/>
      <rect x="${x + 0.06 * w}" y="${y + 0.74 * h}" width="${0.03 * w}" height="${0.24 * h}" fill="#2A1E16"/>
      <rect x="${x + 0.55 * w}" y="${y + 0.74 * h}" width="${0.03 * w}" height="${0.24 * h}" fill="#2A1E16"/>
      <rect x="${x + 0.7 * w}" y="${y + 0.7 * h}" width="${0.24 * w}" height="${0.26 * h}" rx="${0.02 * w}" fill="#2B2B30"/>
      <rect x="${x}" y="${y + 0.62 * h}" width="${w}" height="${0.38 * h}" fill="#C8B49A" opacity="${lift}"/>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#FF9F45" opacity="${0.3 * warm}"/>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#6EA6FF" opacity="${0.26 * (1 - warm)}"/>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#000" opacity="${dark}"/>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#FFF" opacity="${bright}"/>
    </g>`;
}

function rangeStage(frame, ctx, u, gx, gy, w, h) {
  // RAW on the left, JPEG on the right. Timed to the narration's "a wider range of light" and
  // "no white balance decided yet" (Matilda), as shares of the beat.
  const T = ctx.durationInFrames;
  const gap = 0.06 * w, pw = (w - gap) / 2, ph = h - 96 * u, py = gy + 34 * u;
  const lx = gx, rx = gx + pw + gap;
  const down = interpolate(frame, [0.28 * T, 0.4 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const wb = interpolate(frame, [0.43 * T, 0.55 * T, 0.68 * T], [0, 1, 0.6], { easing: Easing.inOutSine, clamp: true });
  const raw = room(lx, py, pw, ph, "raw", { exposure: -0.6 * down, warm: 0.35 + 0.6 * wb, shadows: 0,
    detail: down, clip: 1 - down });
  const jpeg = room(rx, py, pw, ph, "jpg", { exposure: -0.6 * down, warm: 0.35, shadows: 0,
    detail: 0, clip: 1 });
  const label = (x, text, sub) => mono(x, py - 14 * u, text, 18 * u, BRASS) + mono(x + pw, py - 14 * u, sub, 14 * u, PAPER, 0.6, "end");
  const note = (x, text, o) => mono(x, py + ph + 34 * u, text, 16 * u, PAPER, 0.9 * o);
  return `${label(lx, "RAW", "WHAT THE SENSOR RECORDED")}${label(rx, "JPEG", "ALREADY DEVELOPED")}
    ${raw}${frameRect(lx, py, pw, ph, u)}${jpeg}${frameRect(rx, py, pw, ph, u)}
    ${note(lx, wb > 0.05 ? "WHITE BALANCE  ·  STILL OPEN" : "EXPOSURE DOWN  ·  DETAIL COMES BACK", down)}
    ${note(rx, wb > 0.05 ? "WHITE BALANCE  ·  BAKED IN" : "EXPOSURE DOWN  ·  FLAT GREY", down)}`;
}

function sliderRow(x, y, w, u, name, value, active) {
  // A develop setting: its name, a bar and a knob at `value` (0…1).
  const bx = x, by = y + 30 * u, bw = w;
  return `${mono(x, y, name, 19 * u, active ? BRASS : PAPER, active ? 1 : 0.75)}
    <rect x="${bx}" y="${by - 2 * u}" width="${bw}" height="${4 * u}" rx="${2 * u}" fill="${PAPER}" opacity="0.25"/>
    <rect x="${bx}" y="${by - 2 * u}" width="${bw * value}" height="${4 * u}" rx="${2 * u}" fill="${GREEN}"/>
    <circle cx="${bx + bw * value}" cy="${by}" r="${12 * u}" fill="${active ? BRASS : PAPER}"/>`;
}

function developStage(frame, ctx, u, gx, gy, w, h) {
  // Camera data → settings → picture. Timed to "white balance", "exposure" and "shadows", then
  // "many ways".
  const T = ctx.durationInFrames;
  const dw = w * 0.2, pw = w * 0.4, ph = pw * 0.85, sw = w - dw - pw - w * 0.18;
  const dx = gx, sx = gx + dw + w * 0.09, px = gx + w - pw, py = gy + (h - ph) / 2 - 6 * u;
  const step = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const again = step(0.84, 0.93);
  const wb = 0.3 + 0.45 * step(0.35, 0.42) - 0.55 * again;
  const ex = 0.5 + 0.12 * step(0.43, 0.5) + 0.2 * again;
  const sh = 0.45 + 0.3 * step(0.52, 0.6) - 0.3 * again;
  // The data block: a dim mosaic of red, green and blue photosites.
  let mosaic = "";
  const cells = 9, side = dw / cells, tall = ph / cells;
  for (let j = 0; j < cells; j++) {
    for (let i = 0; i < cells; i++) {
      const c = (j % 2 === 0) ? (i % 2 === 0 ? "#5E2A2A" : "#2F5A33") : (i % 2 === 0 ? "#2F5A33" : "#2A3A62");
      const lit = 0.45 + 0.55 * Math.abs(Math.sin(i * 1.7 + j * 2.3));
      mosaic += `<rect x="${dx + i * side + u}" y="${py + j * tall + u}" width="${side - 2 * u}"
        height="${tall - 2 * u}" fill="${c}" opacity="${lit}"/>`;
    }
  }
  const arrow = (x0, x1) => `<path d="M ${x0} ${py + ph / 2} L ${x1} ${py + ph / 2}" stroke="${PAPER}" stroke-opacity="0.5"
      stroke-width="${2 * u}"/><path d="M ${x1 - 10 * u} ${py + ph / 2 - 7 * u} L ${x1} ${py + ph / 2} L ${x1 - 10 * u}
      ${py + ph / 2 + 7 * u}" fill="none" stroke="${PAPER}" stroke-opacity="0.5" stroke-width="${2 * u}"/>`;
  const active = (a, b) => frame >= a * T && frame <= b * T + 8;
  const rows = [["WHITE BALANCE", wb, active(0.33, 0.41)], ["EXPOSURE", ex, active(0.42, 0.49)],
    ["SHADOWS", sh, active(0.51, 0.6)]];
  const rowGap = ph / 3.4, ry = py + (ph - rowGap * 2 - 30 * u) / 2;
  const look = { exposure: (ex - 0.5) * 2, warm: wb, shadows: sh - 0.2, detail: 0.6, clip: 0.2 };
  return `${mono(dx, py - 16 * u, "CAMERA DATA", 19 * u, BRASS)}${mosaic}${frameRect(dx, py, dw, ph, u)}
    ${arrow(dx + dw + 10 * u, sx - 12 * u)}
    ${mono(sx, py - 16 * u, "DEVELOP SETTINGS", 19 * u, BRASS)}
    ${rows.map(([n, v, a], i) => sliderRow(sx, ry + i * rowGap, sw, u, n, v, a)).join("")}
    ${arrow(sx + sw + 14 * u, px - 12 * u)}
    ${mono(px, py - 16 * u, again > 0.5 ? "ANOTHER DEVELOPMENT" : "THE PICTURE", 19 * u, BRASS)}
    ${room(px, py, pw, ph, "dev", look)}${frameRect(px, py, pw, ph, u)}`;
}

function layerStage(frame, ctx, u, gx, gy, w, h) {
  // The RAW layer's row, then what it keeps, then the loop back. Timed to "inside its layer",
  // "with its settings" and "develop it again".
  const T = ctx.durationInFrames;
  const fade = (a) => interpolate(frame, [a * T, a * T + 12], [0, 1], { clamp: true });
  // Three boxes stacked down the right, centred in the card; the row level with the middle one.
  const itemH = 118 * u, itemGap = 30 * u, stack = 3 * itemH + 2 * itemGap;
  const by = gy + (h - stack) / 2;
  const rowW = w * 0.4, t = 90 * u, rowH = t + 30 * u, rx = gx;
  const ry = by + itemH + itemGap + (itemH - rowH) / 2;
  const row =`<rect x="${rx}" y="${ry}" width="${rowW}" height="${rowH}" rx="${10 * u}" fill="${GREEN}" opacity="0.55"/>
    <clipPath id="dr-rw-thumb"><rect x="${rx + 15 * u}" y="${ry + 15 * u}" width="${t}" height="${t}"/></clipPath>
    <g clip-path="url(#dr-rw-thumb)">${room(rx + 15 * u - t * 0.17, ry + 15 * u, t * 1.34, t, "th",
      { exposure: 0.1, warm: 0.8, shadows: 0.5, detail: 0.7, clip: 0.2 })}</g>
    ${sans(rx + 34 * u + t, ry + rowH / 2 - 4 * u, "Background", 30 * u, PAPER)}
    ${mono(rx + 34 * u + t, ry + rowH / 2 + 28 * u, "CAMERA RAW", 16 * u, BRASS)}`;
  const loopRoom = 70 * u;
  const bx = gx + rowW + w * 0.1, bw = w - rowW - w * 0.1 - loopRoom;
  const items = [["THE CAMERA FILE", "ITS ORIGINAL BYTES, UNCHANGED", 0.28],
    ["ITS DEVELOP SETTINGS", "WHITE BALANCE, EXPOSURE …", 0.41],
    ["THE DEVELOPMENT", "16-BIT PIXELS ON THE CANVAS", 0.5]];
  const itemY = (i) => by + i * (itemH + itemGap);
  const boxes = items.map(([name, sub, at], i) => {
    const y = itemY(i), o = fade(at);
    return `<g opacity="${o}" transform="translate(${(1 - o) * 30 * u} 0)">
      <rect x="${bx}" y="${y}" width="${bw}" height="${itemH}" rx="${12 * u}" fill="#000" opacity="0.32"/>
      <rect x="${bx}" y="${y}" width="${7 * u}" height="${itemH}" rx="${3 * u}" fill="${BRASS}"/>
      ${mono(bx + 30 * u, y + 50 * u, name, 23 * u, PAPER)}
      ${mono(bx + 30 * u, y + 84 * u, sub, 16 * u, PAPER, 0.65)}</g>`;
  }).join("");
  // A line from the row to each box, drawn as its box arrives.
  const ax = rx + rowW, ay = ry + rowH / 2;
  const lines = items.map(([, , at], i) => {
    const y = itemY(i) + itemH / 2;
    return `<path d="M ${ax} ${ay} C ${ax + 50 * u} ${ay} ${bx - 60 * u} ${y} ${bx - 8 * u} ${y}" fill="none"
      stroke="${PAPER}" stroke-opacity="${0.45 * fade(at)}" stroke-width="${2 * u}"/>`;
  }).join("");
  // The loop on the right: settings → development, labelled DEVELOP AGAIN under it.
  const loop = fade(0.75);
  const lx = bx + bw + 6 * u, y1 = itemY(1) + itemH / 2, y2 = itemY(2) + itemH / 2;
  const loopPath = `<path d="M ${lx} ${y1} C ${lx + 58 * u} ${y1} ${lx + 58 * u} ${y2} ${lx + 10 * u} ${y2}" fill="none"
      stroke="${BRASS}" stroke-width="${3.5 * u}" opacity="${loop}"/>
    <path d="M ${lx + 22 * u} ${y2 - 10 * u} L ${lx + 8 * u} ${y2} L ${lx + 22 * u} ${y2 + 10 * u}" fill="none"
      stroke="${BRASS}" stroke-width="${3.5 * u}" opacity="${loop}"/>`;
  const save = fade(0.59);
  return `${mono(rx, ry - 18 * u, "LAYERS", 17 * u, PAPER, 0.6)}${row}${lines}${boxes}${loopPath}
    ${mono(bx + bw + loopRoom, itemY(2) + itemH + 30 * u, "DEVELOP AGAIN", 18 * u, BRASS, loop, "end")}
    ${mono(rx, ry + rowH + 54 * u, "SAVE THE DOCUMENT:", 19 * u, BRASS, save)}
    ${mono(rx, ry + rowH + 86 * u, "ALL THREE GO WITH IT", 19 * u, PAPER, 0.85 * save)}`;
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
  const stage = props.stage === "develop" ? developStage : props.stage === "layer" ? layerStage : rangeStage;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frame, ctx, u, gx, gy, w, h)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
