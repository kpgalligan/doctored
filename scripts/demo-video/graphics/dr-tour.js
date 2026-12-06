// A map of the editor window on dr-mask's card, in one of two stages.
//   parts — the window drawn small: the tool rail, the options bar, the canvas with a photo of a
//           red tram, the panels and the status bar. Each part lights up and takes its label in
//           turn, at the clip fractions `marks` lists (rail, options bar, canvas, panels, status
//           bar), so each lands on the word that names it.
//   tools — the rail drawn large beside its options bar. The selection slot's corner triangle
//           pulses and its tools open in a list beside it: related tools share one slot. Then
//           the Brush is picked and the bar shows its size, hardness and opacity, and then the
//           Gradient, and the bar changes to its gradient, shape and opacity. `marks` gives the
//           clip fractions of the list, the Brush and the Gradient.
export const meta = { name: "Doctored editor tour", durationInFrames: 300 };

export const schema = {
  stage:    { type: "enum", default: "parts", options: ["parts", "tools"] },
  title:    { type: "string", default: "THE EDITOR WINDOW" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const CHROME = "#1E2124", BAR = "#26292D", SLOT = "#33373C", LINE = "#3E4348", TEXT = "#C9CDD1";
const TRAM = "#C8282E", CREAM = "#E9DFC9";

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.12}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, anchor = "start", weight = 600) {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'Source Sans 3'" font-weight="${weight}"
    font-size="${size}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

// A street with a red tram coming down its middle, in the box (x, y, w, h).
function street(x, y, w, h, id) {
  const P = (fx, fy) => `${x + fx * w} ${y + fy * h}`;
  return `<defs>
      <clipPath id="${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath>
      <linearGradient id="${id}-sky" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#E4E1DA"/><stop offset="1" stop-color="#CFCBC2"/></linearGradient>
    </defs>
    <g clip-path="url(#${id})">
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#${id}-sky)"/>
      <path d="M ${P(0, 0)} L ${P(0.34, 0)} L ${P(0.36, 0.42)} L ${P(0.42, 0.66)} L ${P(0, 0.8)} Z" fill="#CDBB9C"/>
      <path d="M ${P(0, 0.1)} L ${P(0.2, 0.18)} L ${P(0.22, 0.7)} L ${P(0, 0.78)} Z" fill="#B9A585"/>
      <path d="M ${P(1, 0)} L ${P(0.6, 0)} L ${P(0.6, 0.44)} L ${P(0.56, 0.66)} L ${P(1, 0.76)} Z" fill="#D8C7A6"/>
      <path d="M ${P(1, 0.06)} L ${P(0.8, 0.16)} L ${P(0.8, 0.68)} L ${P(1, 0.74)} Z" fill="#C3AF8D"/>
      <path d="M ${P(0, 0.8)} L ${P(0.42, 0.66)} L ${P(0.56, 0.66)} L ${P(1, 0.76)} L ${P(1, 1)} L ${P(0, 1)} Z" fill="#8E8F8D"/>
      <path d="M ${P(0.47, 0.7)} L ${P(0.36, 1)} M ${P(0.52, 0.7)} L ${P(0.66, 1)}" stroke="#6E6F6D" stroke-width="${0.006 * w}"/>
      <rect x="${x + 0.415 * w}" y="${y + 0.36 * h}" width="${0.13 * w}" height="${0.33 * h}" rx="${0.008 * w}" fill="${TRAM}"/>
      <rect x="${x + 0.415 * w}" y="${y + 0.36 * h}" width="${0.13 * w}" height="${0.12 * h}" fill="${CREAM}"/>
      <rect x="${x + 0.43 * w}" y="${y + 0.38 * h}" width="${0.042 * w}" height="${0.08 * h}" fill="#5A4B44"/>
      <rect x="${x + 0.488 * w}" y="${y + 0.38 * h}" width="${0.042 * w}" height="${0.08 * h}" fill="#5A4B44"/>
      <rect x="${x + 0.44 * w}" y="${y + 0.32 * h}" width="${0.08 * w}" height="${0.035 * h}" fill="${TRAM}"/>
      <circle cx="${x + 0.48 * w}" cy="${y + 0.58 * h}" r="${0.012 * w}" fill="#2B2422"/>
      <path d="M ${P(0.48, 0.32)} L ${P(0.48, 0.2)} M ${P(0.2, 0.24)} L ${P(0.8, 0.22)}" stroke="#55524E"
            stroke-width="${0.003 * w}"/>
    </g>`;
}

function pill(cx, cy, text, u, opacity) {
  const size = 15 * u, width = text.length * size * 0.72 + 22 * u, height = 26 * u;
  return `<g opacity="${opacity}">
      <rect x="${cx - width / 2}" y="${cy - height / 2}" width="${width}" height="${height}" rx="${height / 2}" fill="${BRASS}"/>
      ${mono(cx, cy + size * 0.36, text, size, INK, 1, "middle")}
    </g>`;
}

// The window's parts in the box (x, y, W, H): [x, y, w, h] each.
function layout(x, y, W, H) {
  const th = 0.055 * H, ob = 0.07 * H, sb = 0.055 * H, rw = 0.06 * W, pw = 0.23 * W;
  const body = H - th - ob - sb;
  return {
    title: [x, y, W, th],
    options: [x, y + th, W, ob],
    rail: [x, y + th + ob, rw, body],
    canvas: [x + rw, y + th + ob, W - rw - pw, body],
    panels: [x + W - pw, y + th + ob, pw, body],
    status: [x, y + H - sb, W, sb],
  };
}

function partsStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const marks = marksOf(props, [0.1, 0.27, 0.44, 0.6, 0.76]);
  const X = gx + 30 * u, Y = gy + 18 * u, W = w - 60 * u, H = h - 36 * u;
  const L = layout(X, Y, W, H);
  const [rx, ry, rw, rh] = L.rail, [ox, oy, ow, oh] = L.options, [cx, cy, cw, ch] = L.canvas;
  const [px, py, pw, ph] = L.panels, [sx, sy, sw, sh] = L.status, [tx, ty, tw, tht] = L.title;
  // The chrome: title bar, options bar, rail slots, panels, status bar.
  let slots = "";
  const slot = Math.min(rw * 0.62, 30 * u);
  for (let i = 0; i < 12; i++) {
    const sy0 = ry + 10 * u + i * (slot + 6 * u);
    if (sy0 + slot > ry + rh - 40 * u) break;
    slots += `<rect x="${rx + (rw - slot) / 2}" y="${sy0}" width="${slot}" height="${slot}" rx="${4 * u}"
      fill="${i === 0 ? "#3F5E86" : SLOT}"/>`;
    if ([0, 1, 3, 4, 5].includes(i)) {
      const c = [rx + (rw + slot) / 2 - 2 * u, sy0 + slot - 2 * u];
      slots += `<path d="M ${c[0]} ${c[1]} l 0 ${-6 * u} l ${-6 * u} ${6 * u} Z" fill="${TEXT}" opacity="0.8"/>`;
    }
  }
  let fields = "";
  for (let i = 0; i < 4; i++) {
    fields += `<rect x="${ox + 210 * u + i * 92 * u}" y="${oy + oh * 0.25}" width="${78 * u}" height="${oh * 0.5}"
      rx="${4 * u}" fill="${SLOT}"/>`;
  }
  const tabs = ["Layers", "Channels", "Info", "Navigator"];
  let tabRow = "", tabX = px + 10 * u;
  const tabSize = Math.min(12 * u, (pw - 20 * u) / 30);
  tabs.forEach((t, i) => {
    tabRow += sans(tabX, py + 20 * u, t, tabSize, i === 0 ? PAPER : TEXT, i === 0 ? 1 : 0.6);
    tabX += t.length * tabSize * 0.66 + 9 * u;
  });
  const row = (i) => `<rect x="${px + 12 * u}" y="${py + 76 * u + i * 52 * u}" width="${pw - 24 * u}" height="${44 * u}"
      rx="${5 * u}" fill="${i === 0 ? "#2D4566" : SLOT}"/>
    <rect x="${px + 20 * u}" y="${py + 82 * u + i * 52 * u}" width="${32 * u}" height="${32 * u}" fill="${i === 0 ? "#B9A585" : "#55595E"}"/>
    <rect x="${px + 62 * u}" y="${py + 92 * u + i * 52 * u}" width="${pw * 0.42}" height="${10 * u}" rx="${3 * u}" fill="${TEXT}" opacity="0.6"/>`;
  const margin = 16 * u;
  const photoW = Math.min(cw - margin * 2, (ch - margin * 2) * 1.5);
  const photoH = photoW / 1.5;
  const chrome = `
    <rect x="${X}" y="${Y}" width="${W}" height="${H}" rx="${10 * u}" fill="${CHROME}"/>
    <rect x="${tx}" y="${ty}" width="${tw}" height="${tht}" fill="#2C2F33"/>
    <circle cx="${tx + 16 * u}" cy="${ty + tht / 2}" r="${5 * u}" fill="#FF5F57"/>
    <circle cx="${tx + 32 * u}" cy="${ty + tht / 2}" r="${5 * u}" fill="#FEBC2E"/>
    <circle cx="${tx + 48 * u}" cy="${ty + tht / 2}" r="${5 * u}" fill="#28C840"/>
    ${mono(tx + 70 * u, ty + tht / 2 + 5 * u, "red-tram.jpg", 13 * u, TEXT, 0.8)}
    <rect x="${ox}" y="${oy}" width="${ow}" height="${oh}" fill="${BAR}"/>
    <rect x="${ox + 14 * u}" y="${oy + oh * 0.28}" width="${oh * 0.44}" height="${oh * 0.44}" rx="${2 * u}" fill="none"
          stroke="${TEXT}" stroke-width="${1.5 * u}" stroke-dasharray="${3 * u} ${2 * u}"/>
    ${sans(ox + 24 * u + oh * 0.44, oy + oh * 0.5 + 5 * u, "Rectangle Select", 14 * u, PAPER)}
    ${fields}
    <rect x="${rx}" y="${ry}" width="${rw}" height="${rh}" fill="${BAR}"/>${slots}
    <rect x="${rx + 8 * u}" y="${ry + rh - 34 * u}" width="${18 * u}" height="${18 * u}" fill="#000" stroke="${TEXT}"
          stroke-width="${u}"/>
    <rect x="${cx}" y="${cy}" width="${cw}" height="${ch}" fill="#17191B"/>
    ${street(cx + (cw - photoW) / 2, cy + (ch - photoH) / 2, photoW, photoH, "dr-tour-parts-photo")}
    <rect x="${px}" y="${py}" width="${pw}" height="${ph}" fill="${BAR}"/>
    <path d="M ${px} ${py} v ${ph}" stroke="${LINE}" stroke-width="${u}"/>
    ${tabRow}
    <path d="M ${px + 8 * u} ${py + 28 * u} h ${tabs[0].length * tabSize * 0.66 + 4 * u}" stroke="${BRASS}"
          stroke-width="${2 * u}"/>
    <rect x="${px + 12 * u}" y="${py + 40 * u}" width="${pw - 24 * u}" height="${22 * u}" rx="${4 * u}" fill="${SLOT}"/>
    ${row(0)}${row(1)}
    <rect x="${sx}" y="${sy}" width="${sw}" height="${sh}" fill="${BAR}"/>
    <path d="M ${sx} ${sy} h ${sw}" stroke="${LINE}" stroke-width="${u}"/>
    ${mono(sx + 14 * u, sy + sh / 2 + 4 * u, "2048 × 1367 px · 72 ppi  |  RGB · 8-bit · sRGB", 11 * u, TEXT, 0.7)}
    ${mono(sx + sw - 14 * u, sy + sh / 2 + 4 * u, "Rectangle Select · M", 11 * u, TEXT, 0.7, "end")}`;
  // Each part lights up at its mark: a flash that settles to an outline, and its label.
  const parts = [
    [L.rail, "TOOL RAIL", [rx + rw + 74 * u, ry + rh * 0.42]],
    [L.options, "OPTIONS BAR", [ox + ow * 0.76, oy + oh / 2]],
    [L.canvas, "CANVAS", [cx + cw / 2, cy + ch * 0.12]],
    [L.panels, "PANELS", [px + pw / 2, py + ph * 0.62]],
    [L.status, "STATUS BAR", [sx + sw * 0.6, sy + sh / 2]],
  ];
  let lights = "";
  parts.forEach(([[ax, ay, aw, ah], label, [lx, ly]], i) => {
    const at = marks[i] * T;
    const on = interpolate(frame, [at, at + 8], [0, 1], { clamp: true });
    const flash = interpolate(frame, [at, at + 6, at + 26], [0, 0.3, 0.04], { clamp: true });
    // The rail is too narrow for its pill, which sits on the canvas: a notch points it home.
    const notch = i === 0
      ? `<path d="M ${ax + aw + 3 * u} ${ly} l ${12 * u} ${-7 * u} l 0 ${14 * u} Z" fill="${BRASS}" opacity="${on}"/>`
      : "";
    lights += `<rect x="${ax}" y="${ay}" width="${aw}" height="${ah}" fill="${BRASS}" opacity="${flash}"/>
      <rect x="${ax + 1.5 * u}" y="${ay + 1.5 * u}" width="${aw - 3 * u}" height="${ah - 3 * u}" fill="none"
            stroke="${BRASS}" stroke-width="${2.5 * u}" opacity="${on}"/>
      ${notch}${pill(lx, ly, label, u, on)}`;
  });
  return `<g>${chrome}${lights}</g>`;
}

// A rail slot's glyph, centred at (x, y) in a slot of side s.
function glyph(i, x, y, s, u, color) {
  const k = s * 0.3, st = `stroke="${color}" stroke-width="${2 * u}" fill="none" stroke-linecap="round"`;
  switch (i) {
    case 0: return `<rect x="${x - k}" y="${y - k * 0.8}" width="${2 * k}" height="${1.6 * k}" ${st}
                      stroke-dasharray="${4 * u} ${3 * u}"/>`;
    case 1: return `<path d="M ${x - k * 0.6} ${y - k} V ${y + k * 0.6} H ${x + k} M ${x - k} ${y - k * 0.6} H ${x + k * 0.6} V ${y + k}" ${st}/>`;
    case 2: return `<path d="M ${x} ${y - k} V ${y + k} M ${x - k} ${y} H ${x + k}" ${st}/>
                    <path d="M ${x - 4 * u} ${y - k + 4 * u} L ${x} ${y - k} L ${x + 4 * u} ${y - k + 4 * u}" ${st}/>`;
    case 3: return `<path d="M ${x + k} ${y - k} L ${x - k * 0.2} ${y + k * 0.2}" ${st}/>
                    <circle cx="${x - k * 0.45}" cy="${y + k * 0.5}" r="${k * 0.4}" fill="${color}"/>`;
    case 4: return `<rect x="${x - k}" y="${y - k * 0.45}" width="${2 * k}" height="${0.9 * k}" rx="${0.45 * k}" ${st}
                      transform="rotate(-40 ${x} ${y})"/>
                    <path d="M ${x - 3 * u} ${y} H ${x + 3 * u} M ${x} ${y - 3 * u} V ${y + 3 * u}" ${st}/>`;
    case 5: return `<circle cx="${x}" cy="${y}" r="${k}" ${st}/>
                    <path d="M ${x} ${y - k} A ${k} ${k} 0 0 0 ${x} ${y + k} Z" fill="${color}"/>`;
    case 6: return `<path d="M ${x} ${y - k} C ${x + k * 0.9} ${y} ${x + k * 0.8} ${y + k} ${x} ${y + k} C ${x - k * 0.8} ${y + k} ${x - k * 0.9} ${y} ${x} ${y - k} Z" fill="${color}"/>`;
    default: return `<defs><linearGradient id="dr-tour-g${i}" x1="0" x2="1"><stop offset="0" stop-color="#000"/>
                       <stop offset="1" stop-color="${color}"/></linearGradient></defs>
                     <rect x="${x - k}" y="${y - k * 0.7}" width="${2 * k}" height="${1.4 * k}" fill="url(#dr-tour-g${i})"
                       stroke="${color}" stroke-width="${u}"/>`;
  }
}

// One labelled field of the options bar at x: answers its markup and its right edge.
function field(x, cy, label, value, u, opacity) {
  const size = 12 * u, lw = label.length * size * 0.7, vw = value.length * 9 * u + 22 * u;
  return [`<g opacity="${opacity}">
      ${mono(x, cy + 4 * u, label, size, TEXT, 0.75)}
      <rect x="${x + lw + 8 * u}" y="${cy - 13 * u}" width="${vw}" height="${26 * u}" rx="${4 * u}" fill="${SLOT}"/>
      ${mono(x + lw + 18 * u, cy + 5 * u, value, 13 * u, PAPER)}
    </g>`, x + lw + 8 * u + vw + 22 * u];
}

function toolsStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mList, mBrush, mGradient] = marksOf(props, [0.06, 0.55, 0.8]);
  const step = (at) => interpolate(frame, [at * T, at * T + 8], [0, 1], { clamp: true });
  const list = step(mList) * (1 - step(mBrush - 0.04));
  const brush = step(mBrush) * (1 - step(mGradient));
  const gradient = step(mGradient);
  const select = 1 - step(mBrush);
  // The bar across the top, the rail down the left, the photo beside it.
  const bx = gx + 20 * u, by = gy + 18 * u, bw = w - 40 * u, bh = 56 * u, bcy = by + bh / 2;
  const rx = bx, ry = by + bh + 10 * u, rw = 74 * u, rh = gy + h - 18 * u - ry;
  const s = 52 * u, gap = 8 * u;
  const slotY = (i) => ry + 12 * u + i * (s + gap);
  const current = gradient > 0.5 ? 7 : brush > 0.5 ? 3 : 0;
  let slots = "";
  for (let i = 0; i < 8; i++) {
    const x0 = rx + (rw - s) / 2, y0 = slotY(i);
    const chosen = i === current;
    slots += `<rect x="${x0}" y="${y0}" width="${s}" height="${s}" rx="${7 * u}" fill="${chosen ? "#2F4A70" : SLOT}"/>`;
    if (chosen) {
      slots += `<rect x="${x0 - 2 * u}" y="${y0 - 2 * u}" width="${s + 4 * u}" height="${s + 4 * u}" rx="${8 * u}"
        fill="none" stroke="${BRASS}" stroke-width="${2.5 * u}"/>`;
    }
    slots += glyph(i, x0 + s / 2, y0 + s / 2, s, u, PAPER);
    if ([0, 1, 3, 4, 5].includes(i)) {
      const pulse = i === 0 ? list * (0.5 + 0.5 * Math.sin(frame / 4)) : 0;
      const c = [x0 + s - 3 * u, y0 + s - 3 * u], leg = (7 + 4 * pulse) * u;
      slots += `<path d="M ${c[0]} ${c[1]} l 0 ${-leg} l ${-leg} ${leg} Z" fill="${pulse > 0 ? BRASS : TEXT}"/>`;
    }
  }
  const cx = rx + rw + 16 * u, cy = ry, cw = gx + w - 20 * u - cx, ch = rh;
  const photoW = Math.min(cw, ch * 1.5), photoH = photoW / 1.5;
  // The options bar's three faces: Rectangle Select, the Brush and the Gradient.
  const x0 = bx + 16 * u;
  const name = (glyphIndex, text, opacity) => `<g opacity="${opacity}">
      ${glyph(glyphIndex, x0 + 14 * u, bcy, 40 * u, u, PAPER)}
      ${sans(x0 + 34 * u, bcy + 6 * u, text, 18 * u, PAPER)}</g>`;
  let selectFace = name(0, "Rectangle Select", select);
  let [f, next] = field(x0 + 210 * u, bcy, "FEATHER", "0 px", u, select);
  selectFace += f;
  let brushFace = name(3, "Brush", brush);
  next = x0 + 130 * u;
  for (const [label, value] of [["SIZE", "24 px"], ["HARDNESS", "100%"], ["OPACITY", "100%"]]) {
    [f, next] = field(next, bcy, label, value, u, brush);
    brushFace += f;
  }
  let gradientFace = name(7, "Gradient", gradient);
  const sx = x0 + 150 * u;
  gradientFace += `<g opacity="${gradient}">
      <defs><linearGradient id="dr-tour-strip" x1="0" x2="1"><stop offset="0" stop-color="#000"/>
        <stop offset="1" stop-color="#FFF"/></linearGradient></defs>
      <rect x="${sx}" y="${bcy - 13 * u}" width="${110 * u}" height="${26 * u}" rx="${4 * u}" fill="url(#dr-tour-strip)"
            stroke="${LINE}" stroke-width="${u}"/>`;
  for (let i = 0; i < 5; i++) {
    const qx = sx + 130 * u + i * 32 * u;
    gradientFace += `<rect x="${qx}" y="${bcy - 13 * u}" width="${28 * u}" height="${26 * u}" rx="${4 * u}"
      fill="${i === 0 ? "#2F4A70" : SLOT}"/>
      <circle cx="${qx + 14 * u}" cy="${bcy}" r="${(4 + i) * u}" fill="none" stroke="${PAPER}" stroke-width="${1.4 * u}"
              opacity="0.8"/>`;
  }
  [f, next] = field(sx + 310 * u, bcy, "OPACITY", "100%", u, 1);
  gradientFace += f + `</g>`;
  // The selection slot's tools, in a list beside it.
  const names = ["Rectangle Select", "Ellipse Select", "Polygonal Lasso", "Freehand Lasso", "Magnetic Lasso",
    "Magic Wand", "Quick Selection", "Object Selection", "Subject Select"];
  const lx = rx + rw + 10 * u, ly = slotY(0), rowH = 34 * u, lw = 290 * u;
  const open = interpolate(list, [0, 1], [0, 1], { easing: Easing.outCubic, clamp: true });
  let rows = "";
  names.forEach((n, i) => {
    const shown = interpolate(frame, [mList * T + 4 + i * 2, mList * T + 10 + i * 2], [0, 1], { clamp: true });
    rows += `<g opacity="${shown}">
        <circle cx="${lx + 20 * u}" cy="${ly + 22 * u + i * rowH}" r="${4 * u}" fill="${i === 0 ? BRASS : TEXT}"/>
        ${sans(lx + 36 * u, ly + 28 * u + i * rowH, n, 17 * u, i === 0 ? PAPER : TEXT, 1, "start", i === 0 ? 700 : 500)}
      </g>`;
  });
  const flyout = `<g opacity="${open}">
      <rect x="${lx}" y="${ly}" width="${lw}" height="${names.length * rowH + 12 * u}" rx="${8 * u}" fill="#2A2D31"
            stroke="${LINE}" stroke-width="${u}"/>
      ${rows}
      ${pill(lx + lw / 2 + 20 * u, ly + names.length * rowH + 44 * u, "ONE SLOT · RELATED TOOLS", u, 1)}
    </g>`;
  return `<g>
      <rect x="${bx}" y="${by}" width="${bw}" height="${bh}" rx="${8 * u}" fill="${BAR}"/>
      ${selectFace}${brushFace}${gradientFace}
      <rect x="${rx}" y="${ry}" width="${rw}" height="${rh}" rx="${8 * u}" fill="${BAR}"/>${slots}
      <rect x="${cx}" y="${cy}" width="${cw}" height="${ch}" rx="${6 * u}" fill="#17191B"/>
      ${street(cx + (cw - photoW) / 2, cy + (ch - photoH) / 2, photoW, photoH, "dr-tour-tools-photo")}
      ${flyout}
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
  const picture = props.stage === "tools"
    ? toolsStage(frame, props, ctx, u, gx, gy, w, h)
    : partsStage(frame, props, ctx, u, gx, gy, w, h);
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      <defs><clipPath id="dr-tour-picture"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath></defs>
      <g clip-path="url(#dr-tour-picture)">${picture}</g>
      <rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3"
            stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
