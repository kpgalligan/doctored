// The Assistant on the house card, in one of three stages, each with three stations lit as the
// narration reaches them (`marks`, the builder's `mark_words`):
//   ask  — a request typed in plain words; the tools it calls appear as the panel lists them
//          ("⚙ render", "⚙ crop"); the drawn photo is cropped to a square.
//   look — the render tool: a copy of the canvas goes to the model before the edit, and
//          another after it, with a check.
//   key  — the person's own key goes straight from the Mac to Anthropic's API, with no
//          Doctored server between; every edit is one step of the document's own Undo.
export const meta = { name: "Doctored Assistant", durationInFrames: 300 };

export const schema = {
  stage:    { type: "enum", default: "ask", options: ["ask", "look", "key"] },
  title:    { type: "string", default: "THE ASSISTANT" },
  footer:   { type: "string", default: "VIEW  ▸  ASSISTANT" },
  request:  { type: "string", default: "Crop this to a square around the big cliff." },
  tools:    { type: "string", default: "render,crop,render" },
  steps:    { type: "string", default: "Crop,Warm,Vignette" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 210 },
  y:        { type: "number", default: 200 },
  width:    { type: "number", default: 1500, min: 1100, max: 1800 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564", EMBER = "#F4653F";
const DIM = 0.22;  // a station before its words

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "middle") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.1}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'Source Sans 3'" font-weight="600"
    font-size="${size}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// A drawn valley: a granite cliff between pines over a river, `w` x `h` at (x, y). `crop` 0…1
// closes a centred square on it: the sides dim and a brass frame marks the square.
function valley(x, y, w, h, u, id, crop = 0) {
  const tree = (tx, base, tw, th, fill) => `<path d="M ${tx} ${base - th} L ${tx + tw / 2} ${base}
    L ${tx - tw / 2} ${base} Z" fill="${fill}"/>`;
  let trees = "";
  [[0.04, 0.5], [0.12, 0.62], [0.2, 0.46], [0.28, 0.4]].forEach(([s, t]) => {
    trees += tree(x + s * w, y + 0.8 * h, 0.1 * w, t * h, "#2F5D3A");
  });
  [[0.72, 0.42], [0.8, 0.58], [0.88, 0.5], [0.96, 0.66]].forEach(([s, t]) => {
    trees += tree(x + s * w, y + 0.8 * h, 0.1 * w, t * h, "#4F7F3B");
  });
  const side = ((w - h) / 2) * crop;
  return `<defs><linearGradient id="dr-as-sky-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#6F9BD1"/><stop offset="1" stop-color="#CFE0EE"/></linearGradient>
      <clipPath id="dr-as-clip-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${6 * u}"/></clipPath></defs>
    <g clip-path="url(#dr-as-clip-${id})">
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-as-sky-${id})"/>
      <path d="M ${x + 0.34 * w} ${y + 0.8 * h} L ${x + 0.42 * w} ${y + 0.3 * h} L ${x + 0.47 * w} ${y + 0.14 * h}
        L ${x + 0.55 * w} ${y + 0.12 * h} L ${x + 0.6 * w} ${y + 0.26 * h} L ${x + 0.68 * w} ${y + 0.8 * h} Z"
        fill="#A8A39B"/>
      <path d="M ${x + 0.47 * w} ${y + 0.14 * h} L ${x + 0.5 * w} ${y + 0.8 * h} L ${x + 0.42 * w} ${y + 0.8 * h}
        L ${x + 0.42 * w} ${y + 0.3 * h} Z" fill="#8C877F"/>
      ${trees}
      <rect x="${x}" y="${y + 0.8 * h}" width="${w}" height="${0.2 * h}" fill="#3E5A52"/>
      <rect x="${x}" y="${y}" width="${side}" height="${h}" fill="#000" opacity="0.72"/>
      <rect x="${x + w - side}" y="${y}" width="${side}" height="${h}" fill="#000" opacity="0.72"/>
    </g>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${6 * u}" fill="none" stroke="${PAPER}"
      stroke-opacity="0.3" stroke-width="${1.5 * u}"/>
    <rect x="${x + (w - h) / 2}" y="${y}" width="${h}" height="${h}" fill="none" stroke="${BRASS}"
      stroke-width="${3 * u}" opacity="${crop}"/>`;
}

function arrow(xa, xb, y, u, share, opacity = 1) {
  const xe = xa + (xb - xa) * share;
  return `<g opacity="${opacity}"><path d="M ${xa} ${y} L ${xe} ${y}" stroke="${BRASS}" stroke-width="${2.5 * u}"
      stroke-linecap="round" opacity="${0.3 + 0.6 * share}"/>
    <path d="M ${xe - 9 * u} ${y - 8 * u} L ${xe} ${y} L ${xe - 9 * u} ${y + 8 * u}" fill="none" stroke="${BRASS}"
      stroke-width="${2.5 * u}" stroke-linecap="round" stroke-linejoin="round" opacity="${share}"/></g>`;
}

// A small gear, drawn (the type has no ⚙): a ring and eight teeth around (x, y).
function gear(x, y, u) {
  let teeth = "";
  for (let i = 0; i < 8; i++) {
    const a = (i * Math.PI) / 4;
    teeth += `M ${x + 7 * u * Math.cos(a)} ${y + 7 * u * Math.sin(a)} L ${x + 10 * u * Math.cos(a)} ${y + 10 * u * Math.sin(a)} `;
  }
  return `<circle cx="${x}" cy="${y}" r="${5.5 * u}" fill="none" stroke="${BRASS}" stroke-width="${2.5 * u}"/>
    <path d="${teeth}" stroke="${BRASS}" stroke-width="${2.5 * u}" stroke-linecap="round"/>`;
}

// The request split into two lines near its middle word break.
function twoLines(text) {
  const words = String(text).split(" ");
  let best = 1, bestGap = Infinity;
  for (let i = 1; i < words.length; i++) {
    const gap = Math.abs(words.slice(0, i).join(" ").length - words.slice(i).join(" ").length);
    if (gap < bestGap) { best = i; bestGap = gap; }
  }
  return [words.slice(0, best).join(" "), words.slice(best).join(" ")];
}

function askStage(frame, props, T, u, cx, cy, level, lit, ease, marks) {
  // 1: the Assistant tab with the request typing into a bubble.
  const pw = 360 * u, ph = 300 * u, px = cx[0] - pw / 2, py = cy - ph / 2;
  const typed = Math.round(String(props.request).length * ease(marks[0], marks[0] + 0.18));
  // Split once, so a line break never jumps while the words type in.
  const [fullA, fullB] = twoLines(props.request);
  const lineA = fullA.slice(0, typed), lineB = fullB.slice(0, Math.max(0, typed - fullA.length - 1));
  const s1 = `<g opacity="${level(0)}">
    <rect x="${px}" y="${py}" width="${pw}" height="${ph}" rx="${12 * u}" fill="#1B2621" stroke="${PAPER}"
      stroke-opacity="0.3" stroke-width="${1.5 * u}"/>
    ${mono(px + 18 * u, py + 30 * u, "ASSISTANT", 14 * u, BRASS, 0.9, "start")}
    <rect x="${px + 40 * u}" y="${py + 50 * u}" width="${pw - 58 * u}" height="${78 * u}" rx="${12 * u}" fill="${TEAL}"/>
    ${sans(px + 56 * u, py + 82 * u, lineA, 21 * u, PAPER)}
    ${sans(px + 56 * u, py + 110 * u, lineB, 21 * u, PAPER)}
  </g>`;

  // 2: the tools it calls, one chip each as the panel lists them.
  const tools = String(props.tools).split(",").map((t) => t.trim()).filter(Boolean);
  const tw = 210 * u, th = 40 * u, tx = cx[1] - tw / 2, ty = cy - (tools.length * (th + 10 * u)) / 2;
  let rows = "";
  tools.forEach((name, i) => {
    const on = ease(marks[1] + i * 0.07, marks[1] + i * 0.07 + 0.04);
    const ry = ty + i * (th + 10 * u);
    rows += `<g opacity="${0.15 + 0.85 * on}"><rect x="${tx}" y="${ry}" width="${tw}" height="${th}" rx="${8 * u}"
      fill="#1B2621" stroke="${BRASS}" stroke-opacity="0.6" stroke-width="${1.5 * u}"/>
      ${gear(tx + 24 * u, ry + th / 2, u)}${mono(tx + 46 * u, ry + th / 2 + 6 * u, name, 17 * u, PAPER, 0.9, "start")}</g>`;
  });
  const s2 = `<g opacity="${level(1)}">${rows}</g>`;

  // 3: the photo, cropped to a square as the crop chip lights.
  const vw = 400 * u, vh = 270 * u, vx = cx[2] - vw / 2 + 30 * u;
  const crop = ease(marks[2], marks[2] + 0.12, Easing.inOutCubic);
  const s3 = `<g opacity="${level(2)}">${valley(vx, cy - vh / 2, vw, vh, u, "ask", crop)}</g>`;

  return { body: s1 + s2 + s3 + arrow(px + pw + 16 * u, tx - 14 * u, cy, u, lit[1])
                 + arrow(tx + tw + 14 * u, vx - 16 * u, cy, u, lit[2]),
           labels: [["YOUR REQUEST", "IN PLAIN WORDS"], ["DOCTORED'S OWN TOOLS", "LISTED AS IT WORKS"],
                    ["YOUR PHOTO", "EDITED IN PLACE"]],
           at: [cx[0], cx[1], vx + vw / 2] };
}

function lookStage(frame, props, T, u, cx, cy, level, lit, ease, marks) {
  // 1: the photo; 2: a copy of it flies to the model; 3: after the edit, another, and a check.
  const vw = 440 * u, vh = 290 * u, vx = cx[0] - vw / 2 + 40 * u, vy = cy - vh / 2;
  const crop = ease(marks[2] - 0.06, marks[2], Easing.inOutCubic);
  const ex = cx[2], ey = cy, r = 74 * u;
  const fly = (at, id, cropped) => {
    const t = ease(at, at + 0.1, Easing.inOutCubic);
    const w = vw * (1 - 0.7 * t), h = vh * (1 - 0.7 * t);
    const x = vx + (ex - w / 2 - vx) * t, y = vy + (ey - h / 2 - vy) * t;
    const gone = ease(at + 0.1, at + 0.14);
    return t > 0 ? `<g opacity="${0.9 * (1 - gone)}">${valley(x, y, w, h, u, id, cropped)}</g>` : "";
  };
  const check = ease(marks[2] + 0.12, marks[2] + 0.17, Easing.outCubic);
  const s1 = `<g opacity="${level(0)}">${valley(vx, vy, vw, vh, u, "look", crop)}</g>`;
  const eye = `<g opacity="${level(1)}">
    <circle cx="${ex}" cy="${ey}" r="${r}" fill="#1B2621" stroke="${PAPER}" stroke-opacity="0.35" stroke-width="${2 * u}"/>
    <path d="M ${ex - 44 * u} ${ey} Q ${ex} ${ey - 34 * u} ${ex + 44 * u} ${ey} Q ${ex} ${ey + 34 * u} ${ex - 44 * u} ${ey} Z"
      fill="none" stroke="${BRASS}" stroke-width="${3 * u}"/>
    <circle cx="${ex}" cy="${ey}" r="${13 * u}" fill="${BRASS}"/>
    <g opacity="${check}"><circle cx="${ex + 56 * u}" cy="${ey - 56 * u}" r="${22 * u}" fill="${TEAL}"/>
      <path d="M ${ex + 45 * u} ${ey - 56 * u} L ${ex + 53 * u} ${ey - 47 * u} L ${ex + 68 * u} ${ey - 66 * u}" fill="none"
        stroke="${PAPER}" stroke-width="${4 * u}" stroke-linecap="round" stroke-linejoin="round"/></g>
  </g>`;
  return { body: s1 + arrow(vx + vw + 24 * u, ex - r - 18 * u, cy, u, lit[1]) + eye
                 + fly(marks[1], "fly1", 0) + fly(marks[2] + 0.02, "fly2", 1),
           labels: [["THE CANVAS", "AS YOU SEE IT"], ["THE RENDER TOOL", "A COPY, AS AN IMAGE"],
                    ["BEFORE AN EDIT", "AND AFTER IT"]],
           at: [vx + vw / 2, (vx + vw + ex - r) / 2, ex] };
}

function keyStage(frame, props, T, u, cx, cy, level, lit, ease, marks) {
  // 1: the Mac and the person's key; 2: straight to Anthropic, no Doctored server between;
  // 3: the document's Undo list, one row per edit.
  const mx = cx[0], my = cy - 10 * u, sw = 230 * u, sh = 150 * u;
  const mac = `<g opacity="${level(0)}">
    <rect x="${mx - sw / 2}" y="${my - sh / 2}" width="${sw}" height="${sh}" rx="${10 * u}" fill="#1B2621"
      stroke="${PAPER}" stroke-opacity="0.5" stroke-width="${2 * u}"/>
    <path d="M ${mx - sw / 2 - 26 * u} ${my + sh / 2 + 16 * u} L ${mx + sw / 2 + 26 * u} ${my + sh / 2 + 16 * u}"
      stroke="${PAPER}" stroke-opacity="0.5" stroke-width="${6 * u}" stroke-linecap="round"/>
    <circle cx="${mx - 34 * u}" cy="${my}" r="${20 * u}" fill="none" stroke="${BRASS}" stroke-width="${5 * u}"/>
    <path d="M ${mx - 14 * u} ${my} L ${mx + 46 * u} ${my} M ${mx + 30 * u} ${my} L ${mx + 30 * u} ${my + 16 * u}
      M ${mx + 44 * u} ${my} L ${mx + 44 * u} ${my + 12 * u}" stroke="${BRASS}" stroke-width="${5 * u}"
      stroke-linecap="round"/>
  </g>`;
  const ax = cx[1] + 40 * u, aw = 210 * u, ah = 92 * u;
  const api = `<g opacity="${level(1)}">
    <rect x="${ax - aw / 2}" y="${my - ah / 2}" width="${aw}" height="${ah}" rx="${12 * u}" fill="${TEAL}"/>
    ${mono(ax, my - 4 * u, "ANTHROPIC", 18 * u, PAPER)}${mono(ax, my + 22 * u, "API", 18 * u, PAPER, 0.8)}
  </g>`;
  const none = ease(marks[1] + 0.06, marks[1] + 0.1, Easing.outCubic);
  const bx = (mx + sw / 2 + ax - aw / 2) / 2, by = my + 98 * u, bw = 150 * u, bh = 58 * u;
  const server = `<g opacity="${level(1) * 0.9}">
    <rect x="${bx - bw / 2}" y="${by - bh / 2}" width="${bw}" height="${bh}" rx="${8 * u}" fill="none" stroke="${PAPER}"
      stroke-opacity="0.45" stroke-width="${2 * u}" stroke-dasharray="${6 * u} ${6 * u}"/>
    ${mono(bx, by - 3 * u, "DOCTORED", 13 * u, PAPER, 0.55)}${mono(bx, by + 15 * u, "SERVER", 13 * u, PAPER, 0.55)}
    <g stroke="${EMBER}" stroke-width="${6 * u}" stroke-linecap="round" opacity="${none}">
      <path d="M ${bx - 40 * u} ${by - 34 * u} L ${bx + 40 * u} ${by + 34 * u}"/>
      <path d="M ${bx + 40 * u} ${by - 34 * u} L ${bx - 40 * u} ${by + 34 * u}"/></g>
  </g>`;
  const steps = String(props.steps).split(",").map((t) => t.trim()).filter(Boolean);
  const ux = cx[2] + 30 * u, rw = 250 * u, rh = 40 * u, top = cy - (steps.length * (rh + 8 * u)) / 2 - 10 * u;
  let rows = mono(ux - rw / 2, top - 14 * u, "HISTORY", 14 * u, BRASS, 0.9, "start");
  steps.forEach((name, i) => {
    const on = ease(marks[2] + i * 0.05, marks[2] + i * 0.05 + 0.04);
    const ry = top + i * (rh + 8 * u);
    rows += `<g opacity="${0.25 + 0.75 * on}"><rect x="${ux - rw / 2}" y="${ry}" width="${rw}" height="${rh}" rx="${6 * u}"
      fill="${TEAL}" fill-opacity="${0.2 + 0.5 * on}"/>
      ${sans(ux - rw / 2 + 16 * u, ry + rh / 2 + 7 * u, name, 20 * u, PAPER)}
      ${mono(ux + rw / 2 - 14 * u, ry + rh / 2 + 6 * u, "⌘Z", 15 * u, BRASS, 0.8, "end")}</g>`;
  });
  return { body: mac + arrow(mx + sw / 2 + 20 * u, ax - aw / 2 - 12 * u, my, u, lit[1]) + api + server
                 + `<g opacity="${level(2)}">${rows}</g>`,
           labels: [["YOUR OWN KEY", "ON YOUR MAC"], ["STRAIGHT TO ANTHROPIC", "NOTHING IN BETWEEN"],
                    ["EVERY EDIT", "ONE UNDO STEP"]],
           at: [mx, bx + 30 * u, ux] };
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const T = ctx.durationInFrames;
  const W = props.width * u, pad = 30 * u, header = 58 * u, footer = 48 * u, body = 440 * u;
  const H = header + body + footer;
  const x0 = props.x * u, y0 = props.y * u;
  const marks = marksOf(props, [0.05, 0.35, 0.62]);
  const ease = (a, b, e = Easing.inOutSine) => interpolate(frame, [a * T, b * T], [0, 1],
    { easing: e, clamp: true });
  const lit = marks.map((m) => ease(m, m + 0.05));
  const level = (i) => DIM + (1 - DIM) * lit[i];
  const step = (W - 2 * pad) / 3;
  const cx = [0, 1, 2].map((i) => x0 + pad + (i + 0.5) * step);
  const cy = y0 + header + 170 * u;
  const stage = props.stage === "look" ? lookStage : props.stage === "key" ? keyStage : askStage;
  const drawn = stage(frame, props, T, u, cx, cy, level, lit, ease, marks);
  let labels = "";
  drawn.labels.forEach(([key, text], i) => {
    const ly = y0 + header + 380 * u;
    labels += mono(drawn.at[i], ly, key, 19 * u, BRASS, level(i))
      + mono(drawn.at[i], ly + 32 * u, text, 16 * u, PAPER, 0.85 * level(i));
  });
  const fadeIn = props.fade_in ? interpolate(frame, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out ? interpolate(frame, [T - 9, T - 1], [1, 0], { clamp: true }) : 1;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${W}" height="${H}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${W}" height="${H}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${x0 + pad}" y="${y0 + 38 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${drawn.body}${labels}
      <text x="${x0 + pad}" y="${y0 + H - 20 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
