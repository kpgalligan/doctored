// An Actions diagram on dr-raw's card, in one of three stages.
//   record — Start Recording, then each edit lands in the action's list as a step with its
//            settings (ActionRecorder), while the drawn van turns a warm black and white.
//   play   — the saved action's steps run in order on another picture, the drawn tram, each one
//            ticked off as it runs (ActionPlayer.run, one History state a step).
//   batch  — Batch opens every image in the input folder, plays the action on it and writes the
//            result into the output folder, one file after another; the originals stay as they
//            were (BatchRun: a never-shown document per file, written with save_copy).
// `steps` holds the action's rows, `name|settings` separated by ";"; `action` its name. `marks`
// lists the clip fractions where each part starts (the story's `mark_words`, from the voice's
// timestamps); each stage has its own default.
export const meta = { name: "Doctored actions", durationInFrames: 300 };

export const schema = {
  stage:    { type: "enum", default: "record", options: ["record", "play", "batch"] },
  title:    { type: "string", default: "ACTIONS" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  action:   { type: "string", default: "Sepia Look" },
  steps:    { type: "string", default: "Auto Tone|WHOLE IMAGE;Apply Filter: sharpen|AMOUNT 1.5;Apply Filter: black and white|TINT #998A66" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564", REC = "#E5484D";
// A warm black and white: the luma, then pulled toward the tint (Black & White's #998a66).
const SEPIA = `<filter id="dr-ac-sepia" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB">
  <feColorMatrix type="matrix" values="0.323 0.634 0.123 0 0  0.290 0.569 0.111 0 0  0.233 0.458 0.089 0 0  0 0 0 1 0"/>
</filter>`;

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return fallback.map((value, i) => (i < parsed.length ? parsed[i] : value));
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.12}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, anchor = "start", weight = 600) {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'Source Sans 3'" font-weight="${weight}"
    font-size="${size}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// The pictures, drawn. The van is dr-splash's scene, simplified; the tram is a red tram on a
// street between pale houses; the rest are landscapes (sky, ridges, ground) in their own colours.
function van(x, y, w, h) {
  const P = (fx, fy) => `${x + fx * w} ${y + fy * h}`;
  const wheel = (fx) => `<circle cx="${x + fx * w}" cy="${y + 0.77 * h}" r="${0.1 * h}" fill="#151718"/>`;
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#22301F"/>
    <circle cx="${x + 0.1 * w}" cy="${y + 0.15 * h}" r="${0.12 * w}" fill="#3F6B35" opacity="0.6"/>
    <circle cx="${x + 0.85 * w}" cy="${y + 0.12 * h}" r="${0.12 * w}" fill="#6B3A24" opacity="0.6"/>
    <rect x="${x}" y="${y + 0.8 * h}" width="${w}" height="${0.2 * h}" fill="#2B2D2F"/>
    <path d="M ${P(0.2, 0.38)} L ${P(0.2, 0.27)} C ${P(0.2, 0.2)} ${P(0.27, 0.17)} ${P(0.36, 0.17)}
      L ${P(0.7, 0.17)} C ${P(0.78, 0.17)} ${P(0.81, 0.24)} ${P(0.81, 0.3)} L ${P(0.81, 0.38)} Z" fill="#E9E6DF"/>
    <rect x="${x + 0.16 * w}" y="${y + 0.37 * h}" width="${0.68 * w}" height="${0.38 * h}" rx="${0.045 * w}" fill="#3CB4D6"/>
    ${[[0.25, 0.4], [0.43, 0.58], [0.61, 0.76]].map(([a, b]) => `<rect x="${x + a * w}" y="${y + 0.41 * h}"
      width="${(b - a) * w}" height="${0.11 * h}" rx="${0.008 * w}" fill="#22343A"/>`).join("")}
    ${wheel(0.3)}${wheel(0.7)}`;
}

function tram(x, y, w, h) {
  const house = (fx, fw, c) => `<rect x="${x + fx * w}" y="${y}" width="${fw * w}" height="${0.72 * h}" fill="${c}"/>`;
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#D9DDE0"/>
    ${house(0, 0.3, "#B9AE9C")}${house(0.7, 0.3, "#C8BDA8")}
    <rect x="${x}" y="${y + 0.72 * h}" width="${w}" height="${0.28 * h}" fill="#8E8F8C"/>
    <path d="M ${x + 0.42 * w} ${y + h} L ${x + 0.48 * w} ${y + 0.72 * h} M ${x + 0.58 * w} ${y + h}
      L ${x + 0.52 * w} ${y + 0.72 * h}" stroke="#5C5E5C" stroke-width="${0.006 * w}"/>
    <rect x="${x + 0.4 * w}" y="${y + 0.36 * h}" width="${0.2 * w}" height="${0.4 * h}" rx="${0.02 * w}" fill="#D2232A"/>
    <rect x="${x + 0.42 * w}" y="${y + 0.42 * h}" width="${0.16 * w}" height="${0.12 * h}" fill="#F3EEE2"/>
    <rect x="${x + 0.3 * w}" y="${y + 0.62 * h}" width="${0.03 * w}" height="${0.16 * h}" fill="#7A2430"/>`;
}

const LANDS = [
  ["#7FB3E0", "#3F6E4A", "#2E5232"], ["#D8DCD6", "#8C9A55", "#C9B26A"],
  ["#B7C4CC", "#5E6F7A", "#6F6A5E"], ["#4E8FD9", "#E9E4D8", "#4A4C50"],
];

function land(x, y, w, h, i) {
  const [sky, ridge, ground] = LANDS[i % LANDS.length];
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${sky}"/>
    <path d="M ${x} ${y + 0.55 * h} L ${x + 0.3 * w} ${y + 0.3 * h} L ${x + 0.55 * w} ${y + 0.5 * h}
      L ${x + 0.8 * w} ${y + 0.35 * h} L ${x + w} ${y + 0.5 * h} L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="${ridge}"/>
    <rect x="${x}" y="${y + 0.72 * h}" width="${w}" height="${0.28 * h}" fill="${ground}"/>`;
}

// A picture in colour, cross-faded to the warm black and white by `toned` (0…1).
function picture(draw, x, y, w, h, toned, id, opacity = 1) {
  return `<g opacity="${opacity}">
    <defs><clipPath id="dr-ac-clip-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath></defs>
    <g clip-path="url(#dr-ac-clip-${id})">
      <g>${draw(x, y, w, h)}</g>
      <g filter="url(#dr-ac-sepia)" opacity="${toned}">${draw(x, y, w, h)}</g>
    </g>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="1.5"/>
  </g>`;
}

// The action's list: a header with its name (and a REC badge while recording), then the rows,
// each `shown` (0…1) and `done` (0…1, a tick while playing).
function list(props, x, y, w, u, shown, opts = {}) {
  const rows = props.steps.split(";").map((r) => r.split("|"));
  const rowH = 90 * u;
  let out = `<rect x="${x}" y="${y}" width="${w}" height="${70 * u + rowH * rows.length}" rx="${12 * u}"
      fill="#000000" opacity="0.4"/>
    ${sans(x + 22 * u, y + 44 * u, opts.recording ? "Recording" : props.action, 28 * u, PAPER)}`;
  if (opts.recording) {
    out += `<circle cx="${x + w - 92 * u}" cy="${y + 35 * u}" r="${9 * u}" fill="${REC}" opacity="${opts.recording}"/>
      ${mono(x + w - 74 * u, y + 42 * u, "REC", 17 * u, REC, opts.recording)}`;
  }
  rows.forEach(([name, settings], i) => {
    const s = shown[i] || 0, ry = y + 70 * u + i * rowH, slide = (1 - s) * 30 * u;
    const done = opts.done ? opts.done[i] || 0 : 0;
    out += `<g opacity="${s}" transform="translate(${slide} 0)">
        <rect x="${x + 12 * u}" y="${ry}" width="${w - 24 * u}" height="${rowH - 10 * u}" rx="${8 * u}"
              fill="${done ? TEAL : PAPER}" opacity="${done ? 0.35 + 0.4 * done : 0.07}"/>
        ${mono(x + 30 * u, ry + 48 * u, String(i + 1), 20 * u, BRASS)}
        ${sans(x + 70 * u, ry + 38 * u, name, 26 * u, PAPER)}
        ${mono(x + 70 * u, ry + 66 * u, settings || "", 15 * u, PAPER,
          0.6 * (opts.settings === undefined ? 1 : opts.settings))}
        ${done ? `<path d="M ${x + w - 48 * u} ${ry + 40 * u} l ${9 * u} ${9 * u} l ${17 * u} ${-19 * u}" fill="none"
          stroke="${PAPER}" stroke-width="${3.5 * u}" stroke-linecap="round" stroke-linejoin="round" opacity="${done}"/>` : ""}
      </g>`;
  });
  return out;
}

function arrow(x0, y, x1, u, share, label) {
  if (share <= 0) return "";
  const end = x0 + (x1 - x0) * share, s = 9 * u;
  return `<path d="M ${x0} ${y} H ${end}" stroke="${BRASS}" stroke-width="${3 * u}" stroke-linecap="round"/>
    ${share >= 0.98 ? `<path d="M ${end - s} ${y - s} L ${end + 2 * u} ${y} L ${end - s} ${y + s}" fill="none"
      stroke="${BRASS}" stroke-width="${3 * u}" stroke-linecap="round" stroke-linejoin="round"/>` : ""}
    ${mono((x0 + x1) / 2, y - 16 * u, label, 15 * u, BRASS, share, "middle")}`;
}

function recordStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mRec, mEdits, mSettings] = marksOf(props, [0.05, 0.3, 0.65]);
  const on = (at, span = 0.07) => interpolate(frame, [at * T, (at + span) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const shown = [0, 1, 2].map((i) => on(mEdits + i * 0.09));
  // The van tones as the Black & White step lands; Auto Tone's change is too small to draw.
  const tw = 0.46 * w, th = tw * 0.5625, ty = gy + (h - th) / 2 - 10 * u;
  const lx = gx + 0.52 * w, lw = 0.48 * w;
  return `${picture(van, gx, ty, tw, th, shown[2], "rec", on(0, 0.05))}
    ${mono(gx + tw / 2, ty + th + 36 * u, "YOUR EDITS, ONCE", 15 * u, PAPER, 0.8 * on(mEdits), "middle")}
    <g opacity="${on(mRec)}">${list(props, lx, gy + (h - 340 * u) / 2 - 10 * u, lw, u, shown,
      { recording: on(mRec), settings: on(mSettings, 0.1) })}</g>
    ${mono(lx, gy + h - 8 * u, "EACH EDIT IS A STEP, WITH ITS SETTINGS", 14 * u, BRASS, on(mSettings, 0.1))}`;
}

function playStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mPlay, mPicture, mOrder] = marksOf(props, [0.05, 0.3, 0.55]);
  const on = (at, span = 0.07) => interpolate(frame, [at * T, (at + span) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const done = [0, 1, 2].map((i) => on(mOrder + i * 0.1, 0.06));
  const lw = 0.52 * w, tw = 0.36 * w, th = tw * 0.667, tx = gx + w - tw, ty = gy + (h - th) / 2 - 10 * u;
  return `<g opacity="${on(0, 0.05)}">${list(props, gx, gy + (h - 340 * u) / 2 - 10 * u, lw, u, [1, 1, 1], { done })}</g>
    ${arrow(gx + lw + 18 * u, ty + th / 2, tx - 18 * u, u, on(mPlay, 0.1), "PLAY")}
    ${picture(tram, tx, ty, tw, th, done[2], "play", on(mPicture))}
    ${mono(tx + tw / 2, ty + th + 36 * u, "ANOTHER PICTURE", 15 * u, PAPER, 0.8 * on(mPicture), "middle")}
    ${mono(gx, gy + h - 8 * u, "THE SAME STEPS, IN ORDER  ·  ONE HISTORY STATE EACH", 14 * u, BRASS, on(mOrder + 0.24))}`;
}

function folder(x, y, w, h, u, label, opacity) {
  return `<g opacity="${opacity}">
    <path d="M ${x} ${y + 16 * u} V ${y} h ${0.32 * w} l ${12 * u} ${16 * u} Z" fill="${BRASS}" opacity="0.9"/>
    <rect x="${x}" y="${y + 16 * u}" width="${w}" height="${h}" rx="${10 * u}" fill="${BRASS}" opacity="0.18"/>
    <rect x="${x}" y="${y + 16 * u}" width="${w}" height="${h}" rx="${10 * u}" fill="none" stroke="${BRASS}"
          stroke-opacity="0.8" stroke-width="${1.5 * u}"/>
    ${mono(x + w / 2, y + h + 52 * u, label, 15 * u, PAPER, 0.85, "middle")}
  </g>`;
}

function batchStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mFolder, mWrite, mOriginals] = marksOf(props, [0.05, 0.3, 0.68]);
  const on = (at, span = 0.07) => interpolate(frame, [at * T, (at + span) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  // Each folder holds its four pictures two by two, with a margin; the pair sits mid-card.
  const fw = 0.37 * w, cw = (fw - 48 * u) / 2, ch = cw * 0.667, fh = 2 * ch + 78 * u;
  const fy = gy + (h - fh) / 2 - 36 * u, ax = gx + fw + 30 * u, aw = w - 2 * fw - 60 * u;
  const ox = gx + w - fw;
  const cell = (x0, i) => [x0 + 16 * u + (i % 2) * (cw + 16 * u), fy + 40 * u + Math.floor(i / 2) * (ch + 22 * u)];
  let inputs = "", outputs = "";
  for (let i = 0; i < 4; i++) {
    const [ix, iy] = cell(gx, i), [qx, qy] = cell(ox, i);
    const written = on(mWrite + 0.08 + i * 0.07, 0.05);
    inputs += picture((x, y, w2, h2) => land(x, y, w2, h2, i), ix, iy, cw, ch, 0, `in${i}`);
    outputs += picture((x, y, w2, h2) => land(x, y, w2, h2, i), qx, qy, cw, ch, 1, `out${i}`, written);
  }
  // The action between the folders: its name over a box the files pass through.
  const action = on(mWrite, 0.06), mid = fy + 16 * u + fh / 2;
  const box = `<g opacity="${action}">
      <rect x="${ax + 0.2 * aw}" y="${mid - 40 * u}" width="${0.6 * aw}" height="${80 * u}" rx="${12 * u}"
            fill="#000000" opacity="0.45"/>
      ${sans(ax + aw / 2, mid + 9 * u, props.action, 24 * u, PAPER, 1, "middle")}
    </g>`;
  return `${folder(gx, fy, fw, fh, u, "INPUT FOLDER", on(mFolder))}
    <g opacity="${on(mFolder)}">${inputs}</g>
    ${arrow(ax, mid - 70 * u, ax + aw, u, on(mWrite, 0.12), "PLAY ON EACH")}
    ${box}
    ${folder(ox, fy, fw, fh, u, "OUTPUT FOLDER", on(mWrite))}
    ${outputs}
    ${mono(gx, gy + h - 8 * u, "A COPY OF EACH  ·  THE ORIGINALS STAY AS THEY WERE", 14 * u, BRASS, on(mOriginals, 0.1))}`;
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
  const stage = props.stage === "play" ? playStage : props.stage === "batch" ? batchStage : recordStage;
  return svg(ctx, `
    <defs>${SEPIA}</defs>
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
