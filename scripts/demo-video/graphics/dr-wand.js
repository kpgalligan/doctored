// Selecting by colour, on dr-mask's card: a drawn terracotta floor of tiles and grout, with a
// wooden stool on it, in one of three stages.
//   wand       — a click on one tile spreads over it and stops at the grout (Tolerance 32,
//                Contiguous), the rest dims as the canvas dims what is not selected, and a
//                Shift-click adds the tile below.
//   everywhere — Contiguous is turned off, and one click selects every tile of that colour
//                across the floor; raising Tolerance from 32 to 60 takes in the darker tiles.
//   range      — Color Range: a click samples a tile in the captured image, and the coverage
//                preview beside it shows the floor white, its edges grey (partly selected),
//                the grout and the stool black.
// `marks` (three clip fractions, from the builder's `mark_words`) times each stage's events to
// the narration's words; the fallbacks are even shares.
export const meta = { name: "Doctored wand", durationInFrames: 240 };

export const schema = {
  stage:    { type: "enum", default: "wand", options: ["wand", "everywhere", "range"] },
  title:    { type: "string", default: "MAGIC WAND" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 560 },
  y:        { type: "number", default: 150 },
  size:     { type: "number", default: 800, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564";
const GROUT = "#8E8478", WOOD = "#5B3B27";
// The floor: 5 columns by 3 rows. The darker tiles join only at the higher Tolerance.
const COLS = 5, ROWS = 3;
const DARK = new Set(["1,0", "4,1", "0,2", "3,2"]);
// A little variation per tile, so the floor reads as fired clay rather than flat paint.
const SHADE = [0.0, 0.03, -0.02, 0.04, -0.01, 0.02, -0.03, 0.01, 0.03, -0.02, 0.0, 0.02, -0.01, 0.04, -0.03];
// The stool covers the right half of tiles (3, 0) to (4, 1), as shares of the picture.
const STOOL = { x: 0.64, y: 0.12, w: 0.2, h: 0.5 };

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function label(x, y, text, u, fill = BRASS, size = 17, anchor = "start", opacity = 1) {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size * u}" letter-spacing="${2 * u}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function shade(hex, amount) {
  const n = parseInt(hex.slice(1), 16);
  const c = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) =>
    Math.max(0, Math.min(255, Math.round(v * (1 + amount)))));
  return `rgb(${c[0]},${c[1]},${c[2]})`;
}

function tiles(x, y, w, h) {
  // Each tile's rectangle, its grid key and whether it is one of the darker ones.
  const g = 0.014 * w, tw = (w - (COLS + 1) * g) / COLS, th = (h - (ROWS + 1) * g) / ROWS;
  const out = [];
  for (let j = 0; j < ROWS; j++) {
    for (let i = 0; i < COLS; i++) {
      out.push({ key: `${i},${j}`, i, j, x: x + g + i * (tw + g), y: y + g + j * (th + g), w: tw, h: th,
                 dark: DARK.has(`${i},${j}`), shade: SHADE[j * COLS + i] });
    }
  }
  return out;
}

function floor(x, y, w, h) {
  // Grout and tiles.
  let body = `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${GROUT}"/>`;
  for (const t of tiles(x, y, w, h)) {
    body += `<rect x="${t.x}" y="${t.y}" width="${t.w}" height="${t.h}" fill="${shade(t.dark ? "#A9582F" : "#CB7049", t.shade)}"/>`;
  }
  return body;
}

function stool(x, y, w, h, dimmed) {
  // The stool with a cup on it, drawn over the floor and over the selection's display, since
  // it is never selected: dimmed whenever a selection is shown.
  const sx = x + STOOL.x * w, sy = y + STOOL.y * h, sw = STOOL.w * w, sh = STOOL.h * h;
  return `<rect x="${sx}" y="${sy}" width="${sw}" height="${sh}" rx="${0.02 * w}" fill="${WOOD}"/>
    <circle cx="${sx + 0.62 * sw}" cy="${sy + 0.55 * sh}" r="${0.032 * w}" fill="#F4F1EA"/>
    <circle cx="${sx + 0.62 * sw}" cy="${sy + 0.55 * sh}" r="${0.021 * w}" fill="#B2702F"/>
    ${dimmed ? `<rect x="${sx}" y="${sy}" width="${sw}" height="${sh}" rx="${0.02 * w}" fill="#000" fill-opacity="0.42"/>` : ""}`;
}

function picture(x, y, w, h, id, body, dimmed = false, top = "") {
  return `<defs><clipPath id="dr-wd-pic-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath></defs>
    <g clip-path="url(#dr-wd-pic-${id})">${floor(x, y, w, h)}${body}${stool(x, y, w, h, dimmed)}${top}</g>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="1.5"/>`;
}

function selection(x, y, w, h, chosen, frame, u) {
  // The canvas's display: everything outside the selection dimmed, marching ants around it.
  if (!chosen.length) return "";
  const holes = chosen.map((t) => `M ${t.x} ${t.y} h ${t.w} v ${t.h} h ${-t.w} Z`).join(" ");
  const dim = `<path d="M ${x} ${y} h ${w} v ${h} h ${-w} Z ${holes}" fill="#000" fill-opacity="0.42" fill-rule="evenodd"/>`;
  const dash = `stroke-dasharray="${6 * u} ${5 * u}" stroke-dashoffset="${-frame * 0.7 * u}"`;
  const ants = chosen.map((t) => `<rect x="${t.x}" y="${t.y}" width="${t.w}" height="${t.h}" fill="none" stroke="#000"
      stroke-width="${2 * u}"/><rect x="${t.x}" y="${t.y}" width="${t.w}" height="${t.h}" fill="none"
      stroke="#FFF" stroke-width="${2 * u}" ${dash}/>`).join("");
  return dim + ants;
}

function spread(tile, cx, cy, share, id) {
  // The wand's fill running out from the click over its tile, clipped to the tile's edges.
  if (share <= 0 || share >= 1) return "";
  const r = Math.hypot(tile.w, tile.h) * share;
  return `<defs><clipPath id="dr-wd-sp-${id}"><rect x="${tile.x}" y="${tile.y}" width="${tile.w}" height="${tile.h}"/></clipPath></defs>
    <circle cx="${cx}" cy="${cy}" r="${r}" fill="${BRASS}" fill-opacity="0.5" clip-path="url(#dr-wd-sp-${id})"/>`;
}

function pointer(x, y, u, opacity = 1) {
  const s = 1.25 * u;
  return `<path d="M ${x} ${y} l 0 ${26 * s} l ${7 * s} ${-6 * s} l ${5 * s} ${11 * s} l ${4 * s} ${-2 * s}
    l ${-5 * s} ${-11 * s} l ${9 * s} 0 Z" fill="${PAPER}" stroke="${INK}" stroke-width="${1.6 * u}"
    stroke-linejoin="round" opacity="${opacity}"/>`;
}

function ripple(x, y, frame, at, u) {
  const t = interpolate(frame, [at, at + 12], [0, 1], { clamp: true });
  if (t <= 0 || t >= 1) return "";
  return `<circle cx="${x}" cy="${y}" r="${(8 + 30 * t) * u}" fill="none" stroke="${BRASS}"
    stroke-width="${3 * u}" opacity="${1 - t}"/>`;
}

function keycap(x, y, text, u, opacity) {
  const w = (18 + 13 * text.length) * u, h = 34 * u;
  return `<g opacity="${opacity}"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${7 * u}" fill="${PAPER}"/>
    ${label(x + w / 2, y + 23 * u, text, u, INK, 15, "middle")}</g>`;
}

function pill(x, y, text, u, opacity = 1) {
  const w = (28 + 12.4 * text.length) * u, h = 40 * u;
  return `<g opacity="${opacity}"><rect x="${x - w}" y="${y}" width="${w}" height="${h}" rx="${8 * u}" fill="${INK}" opacity="0.86"/>
    ${label(x - w / 2, y + 26 * u, text, u, PAPER, 15, "middle")}</g>`;
}

function glide(frame, from, to, start, end) {
  const t = interpolate(frame, [start, end], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  return [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t];
}

function wandStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mClick, mGrout, mShift] = marksOf(props, [0.2, 0.45, 0.72]).map((m) => m * T);
  const all = tiles(gx, gy, w, h);
  const a = all.find((t) => t.key === "1,1"), b = all.find((t) => t.key === "1,2");
  const pa = [a.x + 0.45 * a.w, a.y + 0.5 * a.h], pb = [b.x + 0.55 * b.w, b.y + 0.45 * b.h];
  const spreadA = interpolate(frame, [mClick, mClick + 0.12 * T], [0, 1], { clamp: true });
  const clickB = mShift + 0.03 * T;
  const spreadB = interpolate(frame, [clickB, clickB + 0.1 * T], [0, 1], { clamp: true });
  const chosen = [...(spreadA >= 1 ? [a] : []), ...(spreadB >= 1 ? [b] : [])];
  let at = glide(frame, [gx + 0.9 * w, gy + 0.95 * h], pa, mClick - 0.14 * T, mClick - 0.01 * T);
  if (frame > mShift - 0.12 * T) at = glide(frame, pa, pb, mShift - 0.12 * T, mShift - 0.01 * T);
  const grout = interpolate(frame, [mGrout, mGrout + 8], [0, 1], { clamp: true });
  const g = 0.014 * w;
  const ring = `<rect x="${a.x - g / 2}" y="${a.y - g / 2}" width="${a.w + g}" height="${a.h + g}" fill="none"
    stroke="${BRASS}" stroke-width="${g * 0.9}" opacity="${grout * (spreadB > 0 ? 0 : 0.9)}"/>`;
  const shift = interpolate(frame, [mShift - 0.06 * T, mShift - 0.02 * T], [0, 1], { clamp: true });
  const body = `${spread(a, pa[0], pa[1], spreadA, "a")}${spread(b, pb[0], pb[1], spreadB, "b")}
    ${selection(gx, gy, w, h, chosen, frame, u)}${ring}`;
  const top = `${ripple(pa[0], pa[1], frame, mClick, u)}${ripple(pb[0], pb[1], frame, clickB, u)}
    ${keycap(at[0] + 26 * u, at[1] + 30 * u, "SHIFT", u, shift)}${pointer(at[0], at[1], u)}`;
  return picture(gx, gy, w, h, "w", body, chosen.length > 0, top)
    + pill(gx + w - 14 * u, gy + 14 * u, "TOLERANCE 32  ·  CONTIGUOUS", u)
    + pill(gx + w - 14 * u, gy + h - 54 * u, spreadB > 0 ? "SHIFT-CLICK ADDS" : "THE GROUT STOPS IT", u,
           Math.max(grout, spreadB > 0 ? 1 : 0));
}

function everywhereStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mOff, mClick, mTol] = marksOf(props, [0.12, 0.38, 0.68]).map((m) => m * T);
  const all = tiles(gx, gy, w, h);
  const seed = all.find((t) => t.key === "2,0");
  const ps = [seed.x + 0.5 * seed.w, seed.y + 0.55 * seed.h];
  const clickTol = mTol + 0.05 * T;
  // Each tile joins a little after the click, nearer tiles first; the stool hides none.
  const joins = (t, click) => {
    const d = Math.hypot(t.x + t.w / 2 - ps[0], t.y + t.h / 2 - ps[1]) / Math.hypot(w, h);
    return frame >= click + (0.02 + d * 0.16) * T;
  };
  const chosen = all.filter((t) => (!t.dark && joins(t, mClick)) || (t.dark && joins(t, clickTol)));
  const off = frame >= mOff;
  const tol = frame >= mTol + 0.02 * T ? "60" : "32";
  // The options strip: Tolerance's field and Contiguous's box.
  const ox = gx + 14 * u, oy = gy + 14 * u, ow = 420 * u, oh = 46 * u;
  const box = `<rect x="${ox + 214 * u}" y="${oy + 13 * u}" width="${20 * u}" height="${20 * u}" rx="${4 * u}"
      fill="${off ? "none" : TEAL}" stroke="${PAPER}" stroke-width="${1.8 * u}"/>
    ${off ? "" : `<path d="M ${ox + 218 * u} ${oy + 23 * u} l ${4 * u} ${5 * u} l ${8 * u} ${-10 * u}" fill="none"
      stroke="${PAPER}" stroke-width="${2.4 * u}" stroke-linecap="round" stroke-linejoin="round"/>`}`;
  const strip = `<rect x="${ox}" y="${oy}" width="${ow}" height="${oh}" rx="${8 * u}" fill="${INK}" opacity="0.86"/>
    ${label(ox + 14 * u, oy + 29 * u, "TOLERANCE", u, PAPER, 14)}
    <rect x="${ox + 128 * u}" y="${oy + 9 * u}" width="${56 * u}" height="${28 * u}" rx="${4 * u}" fill="${PAPER}"
          stroke="${tol === "60" ? BRASS : PAPER}" stroke-width="${2 * u}"/>
    ${label(ox + 156 * u, oy + 29 * u, tol, u, INK, 16, "middle")}
    ${box}${label(ox + 244 * u, oy + 29 * u, "CONTIGUOUS", u, PAPER, 14)}`;
  let at = glide(frame, [gx + 0.5 * w, gy + 0.9 * h], [ox + 224 * u, oy + 24 * u], mOff - 0.1 * T, mOff - 0.01 * T);
  if (frame > mOff + 0.04 * T) at = glide(frame, at, ps, mOff + 0.04 * T, mClick - 0.01 * T);
  if (frame > mClick + 0.2 * T) at = glide(frame, ps, [ox + 156 * u, oy + 24 * u], mClick + 0.2 * T, mTol - 0.01 * T);
  if (frame > mTol + 0.02 * T) at = glide(frame, [ox + 156 * u, oy + 24 * u], ps, mTol + 0.02 * T, clickTol - 0.005 * T);
  const body = selection(gx, gy, w, h, chosen, frame, u);
  const top = `${strip}
    ${ripple(ox + 224 * u, oy + 24 * u, frame, mOff, u)}${ripple(ps[0], ps[1], frame, mClick, u)}
    ${ripple(ps[0], ps[1], frame, clickTol, u)}${pointer(at[0], at[1], u)}`;
  const word = frame >= clickTol ? "TOLERANCE 60: THE DARKER TILES TOO" : "EVERY TILE OF THAT COLOUR";
  return picture(gx, gy, w, h, "e", body, chosen.length > 0, top)
    + pill(gx + w - 14 * u, gy + h - 54 * u, word, u, frame >= mClick ? 1 : 0);
}

function coverage(x, y, w, h, share, u) {
  // Color Range's preview: white where selected, a grey rim where partly, black elsewhere.
  let body = `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#000"/>`;
  const rim = 0.016 * w;
  for (const t of tiles(x, y, w, h)) {
    body += `<rect x="${t.x - rim / 3}" y="${t.y - rim / 3}" width="${t.w + rim / 1.5}" height="${t.h + rim / 1.5}"
        fill="#6E6E6E" opacity="${share}"/>
      <rect x="${t.x + rim / 2}" y="${t.y + rim / 2}" width="${t.w - rim}" height="${t.h - rim}" fill="#B4B4B4"
        opacity="${share}"/>
      <rect x="${t.x + rim}" y="${t.y + rim}" width="${t.w - 2 * rim}" height="${t.h - 2 * rim}" fill="#FFF"
        opacity="${share}"/>`;
  }
  const sx = x + STOOL.x * w, sy = y + STOOL.y * h;
  body += `<rect x="${sx}" y="${sy}" width="${STOOL.w * w}" height="${STOOL.h * h}" rx="${0.02 * w}" fill="#000"/>`;
  return body;
}

function rangeStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mSample, mWhite, mSoft] = marksOf(props, [0.18, 0.5, 0.75]).map((m) => m * T);
  const pw = w * 0.47, ph = Math.min(h - 100 * u, pw * 0.8), py = gy + (h - ph) / 2 + 6 * u;
  const rx = gx + w - pw;
  const t = tiles(gx, py, pw, ph).find((k) => k.key === "1,1");
  const ps = [t.x + 0.5 * t.w, t.y + 0.5 * t.h];
  const at = glide(frame, [gx + pw * 0.5, py + ph * 1.05], ps, mSample - 0.12 * T, mSample - 0.01 * T);
  const shown = interpolate(frame, [mSample + 0.03 * T, mSample + 0.1 * T], [0, 1], { clamp: true });
  const white = interpolate(frame, [mWhite, mWhite + 8], [0, 1], { clamp: true });
  const soft = interpolate(frame, [mSoft, mSoft + 8], [0, 1], { clamp: true });
  // A ring around the grout crossing at the coverage's left, where the grey rims meet.
  const c = tiles(rx, py, pw, ph).find((k) => k.key === "0,1");
  const lr = 40 * u, lx = c.x + c.w + 0.007 * pw, ly = c.y - 0.007 * pw;
  const loupe = `<g opacity="${soft}"><circle cx="${lx}" cy="${ly}" r="${lr}" fill="none" stroke="${BRASS}"
    stroke-width="${3 * u}"/></g>`;
  return picture(gx, py, pw, ph, "r", `${ripple(ps[0], ps[1], frame, mSample, u)}${pointer(at[0], at[1], u)}`)
    + `<g>${coverage(rx, py, pw, ph, shown, u)}</g>
    <rect x="${rx}" y="${py}" width="${pw}" height="${ph}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="1.5"/>
    ${loupe}
    ${label(gx, py - 16 * u, "CAPTURED IMAGE", u, PAPER, 15)}
    ${label(rx, py - 16 * u, "SELECTION COVERAGE", u, PAPER, 15)}
    ${label(rx, py + ph + 34 * u, "WHITE: SELECTED", u, PAPER, 15, "start", white)}
    ${label(rx + pw, py + ph + 34 * u, "GREY: PARTLY", u, BRASS, 15, "end", soft)}`;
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
  const stage = props.stage === "everywhere" ? everywhereStage
    : props.stage === "range" ? rangeStage : wandStage;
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
