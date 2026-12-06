// A layer-mask diagram on dr-mask's card: a drawn blue van against dark leaves, in one of three
// stages.
//   mask   — a layer, its mask and the result side by side: the mask turns grey, then black,
//            band by band, and the result shows the layer, then half of it, then none of it
//            over the transparency checkerboard.
//   adjust — a Grayscale adjustment layer joins the stack above the photo and turns the whole
//            picture black and white; its mask, all white, is ringed.
//   paint  — the Eraser paints black on that mask over the van, and the van's colour comes
//            back where it passes (the Brush would paint it white again); the photo's own row
//            stays untouched.
export const meta = { name: "Doctored layer mask", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "mask", options: ["mask", "adjust", "paint"] },
  title:    { type: "string", default: "LAYER MASK" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const VAN = "#3CB4D6", RUST = "#2A7FA8", ROOF = "#E9E6DF", GLASS = "#22343A";
// The brush's path over the van, as shares of the picture: three passes, out and back.
const BRUSH = [[0.24, 0.45], [0.76, 0.45], [0.77, 0.565], [0.23, 0.565], [0.23, 0.68], [0.77, 0.68]];

function scene(x, y, w, h, id) {
  // Dark leaves, a road with a yellow kerb and a few orange leaves, and the van.
  const P = (fx, fy) => `${x + fx * w} ${y + fy * h}`;
  let leaves = "";
  const spots = [[0.05, 0.12, 0.13, "#3F6B35"], [0.2, 0.05, 0.1, "#2F5A2C"], [0.38, 0.1, 0.09, "#4E7D38"],
    [0.6, 0.04, 0.12, "#2F5A2C"], [0.82, 0.12, 0.12, "#6B3A24"], [0.95, 0.3, 0.1, "#7E4A26"],
    [0.06, 0.45, 0.1, "#5B8A3A"], [0.93, 0.6, 0.09, "#6B3A24"], [0.48, 0.02, 0.07, "#5B8A3A"]];
  for (const [fx, fy, r, c] of spots) {
    leaves += `<circle cx="${x + fx * w}" cy="${y + fy * h}" r="${r * w}" fill="${c}" opacity="0.55"/>`;
  }
  let dots = "";
  for (const [fx, fy] of [[0.12, 0.93], [0.27, 0.95], [0.66, 0.92], [0.7, 0.96], [0.94, 0.93]]) {
    dots += `<ellipse cx="${x + fx * w}" cy="${y + fy * h}" rx="${0.012 * w}" ry="${0.007 * w}" fill="#E39A2B"/>`;
  }
  const roof = `M ${P(0.2, 0.38)} L ${P(0.2, 0.27)} C ${P(0.2, 0.2)} ${P(0.27, 0.17)} ${P(0.36, 0.17)}
    L ${P(0.7, 0.17)} C ${P(0.78, 0.17)} ${P(0.81, 0.24)} ${P(0.81, 0.3)} L ${P(0.81, 0.38)} Z`;
  const windows = [[0.25, 0.4], [0.43, 0.58], [0.61, 0.76]].map(([a, b]) =>
    `<rect x="${x + a * w}" y="${y + 0.41 * h}" width="${(b - a) * w}" height="${0.11 * h}" rx="${0.008 * w}"
       fill="${GLASS}" stroke="#D8DEE0" stroke-width="${0.003 * w}"/>`).join("");
  const rust = [[0.3, 0.62, 0.025], [0.47, 0.68, 0.03], [0.62, 0.6, 0.02], [0.72, 0.66, 0.028]].map(([fx, fy, r]) =>
    `<ellipse cx="${x + fx * w}" cy="${y + fy * h}" rx="${r * w}" ry="${r * 0.6 * w}" fill="${RUST}" opacity="0.8"/>`).join("");
  const wheel = (fx) => `<circle cx="${x + fx * w}" cy="${y + 0.77 * h}" r="${0.1 * h}" fill="#151718"/>
    <circle cx="${x + fx * w}" cy="${y + 0.77 * h}" r="${0.045 * h}" fill="#5F6467"/>`;
  return `<defs><linearGradient id="dr-sp-bg-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#1B2A1C"/><stop offset="1" stop-color="#26301F"/></linearGradient></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-sp-bg-${id})"/>${leaves}
    <rect x="${x}" y="${y + 0.8 * h}" width="${w}" height="${0.2 * h}" fill="#2B2D2F"/>
    <rect x="${x}" y="${y + 0.79 * h}" width="${w}" height="${0.018 * h}" fill="#C9A640"/>${dots}
    <path d="${roof}" fill="${ROOF}"/>
    <rect x="${x + 0.16 * w}" y="${y + 0.37 * h}" width="${0.68 * w}" height="${0.38 * h}" rx="${0.045 * w}" fill="${VAN}"/>
    ${rust}${windows}
    <path d="M ${P(0.17, 0.56)} L ${P(0.83, 0.56)}" stroke="#2C8FB2" stroke-width="${0.006 * w}"/>
    ${wheel(0.3)}${wheel(0.7)}
    <rect x="${x + 0.14 * w}" y="${y + 0.72 * h}" width="${0.07 * w}" height="${0.035 * h}" rx="${0.01 * w}" fill="#E4E4E0"/>
    <rect x="${x + 0.79 * w}" y="${y + 0.72 * h}" width="${0.07 * w}" height="${0.035 * h}" rx="${0.01 * w}" fill="#E4E4E0"/>`;
}

function checker(x, y, w, h, side) {
  let cells = `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#3A3F3C"/>`;
  for (let j = 0; j * side < h; j++) {
    for (let i = (j % 2); i * side < w; i += 2) {
      cells += `<rect x="${x + i * side}" y="${y + j * side}" width="${Math.min(side, w - i * side)}"
        height="${Math.min(side, h - j * side)}" fill="#525853"/>`;
    }
  }
  return cells;
}

function frameRect(x, y, w, h, u, opacity = 0.35) {
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}"
    stroke-opacity="${opacity}" stroke-width="${1.5 * u}"/>`;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1) {
  return `<text x="${x}" y="${y}" font-family="'Source Sans 3'" font-weight="600" font-size="${size}"
    fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

const GREY_FILTER = `<filter id="dr-sp-grey" x="0" y="0" width="1" height="1">
  <feColorMatrix type="saturate" values="0"/></filter>`;

function maskStage(frame, ctx, u, gx, gy, w, h) {
  // LAYER + MASK = RESULT. The mask's bands turn grey, then black.
  const T = ctx.durationInFrames;
  const op = 0.05 * w, pw = (w - 2 * op) / 3, ph = pw * 0.72;
  const py = gy + (h - ph) / 2 - 10 * u;
  const lx = gx, mx = gx + pw + op, rx = gx + 2 * (pw + op);
  // Timed to the narration's "white", "grey" and "black" (Matilda, 2026-12-05).
  const shows = interpolate(frame, [0.43 * T, 0.49 * T], [0, 1], { clamp: true });
  const grey = interpolate(frame, [0.63 * T, 0.69 * T], [0, 1], { clamp: true });
  const black = interpolate(frame, [0.79 * T, 0.85 * T], [0, 1], { clamp: true });
  const bw = pw / 3;
  // A band's colour: white, then its own grey or black as it turns.
  const level = (to, t) => Math.round(255 + (to - 255) * t);
  const hex = (v) => { const s = v.toString(16).padStart(2, "0"); return `#${s}${s}${s}`; };
  const bands = (x0) => `<rect x="${x0}" y="${py}" width="${pw}" height="${ph}" fill="#FFF"/>
    <rect x="${x0 + bw}" y="${py}" width="${bw}" height="${ph}" fill="${hex(level(128, grey))}"/>
    <rect x="${x0 + 2 * bw}" y="${py}" width="${pw - 2 * bw}" height="${ph}" fill="${hex(level(0, black))}"/>`;
  const label = (x, text) => mono(x + pw / 2, py - 22 * u, text, 19 * u, BRASS, 1, "middle");
  const sign = (x, s) => `<text x="${x}" y="${py + ph / 2 + 16 * u}" text-anchor="middle" font-family="'Source Sans 3'"
    font-weight="600" font-size="${48 * u}" fill="${PAPER}" opacity="0.7">${s}</text>`;
  const under = [["SHOWS", shows], ["HALF", grey], ["HIDES", black]].map(([t, o], i) =>
    mono(mx + bw * (i + 0.5), py + ph + 34 * u, t, 16 * u, PAPER, 0.85 * o, "middle")).join("");
  return `<defs>
      <clipPath id="dr-sp-l"><rect x="${lx}" y="${py}" width="${pw}" height="${ph}"/></clipPath>
      <clipPath id="dr-sp-r"><rect x="${rx}" y="${py}" width="${pw}" height="${ph}"/></clipPath>
      <mask id="dr-sp-bands" maskUnits="userSpaceOnUse" x="${rx}" y="${py}" width="${pw}" height="${ph}">${bands(rx)}</mask>
    </defs>
    ${label(lx, "LAYER")}${label(mx, "MASK")}${label(rx, "RESULT")}
    <g clip-path="url(#dr-sp-l)">${scene(lx, py, pw, ph, "l")}</g>${frameRect(lx, py, pw, ph, u)}
    ${sign(lx + pw + op / 2, "+")}
    ${bands(mx)}${frameRect(mx, py, pw, ph, u)}${under}
    ${sign(mx + pw + op / 2, "=")}
    <g clip-path="url(#dr-sp-r)">${checker(rx, py, pw, ph, 14 * u)}
      <g mask="url(#dr-sp-bands)">${scene(rx, py, pw, ph, "r")}</g></g>${frameRect(rx, py, pw, ph, u)}`;
}

function layerRow(u, x, y, w, kind, ring, id) {
  // A Layers panel row: the adjustment's icon and its white mask, or the photo's thumbnail.
  const t = 60 * u, rowH = t + 24 * u, ty = y + 12 * u;
  if (kind === "photo") {
    return `<rect x="${x}" y="${y}" width="${w}" height="${rowH}" rx="${10 * u}" fill="#000" opacity="0.3"/>
      <clipPath id="dr-sp-thumb-${id}"><rect x="${x + 14 * u}" y="${ty}" width="${t}" height="${t}"/></clipPath>
      <g clip-path="url(#dr-sp-thumb-${id})">${scene(x + 14 * u - t * 0.3, ty, t * 1.6, t, `t${id}`)}</g>
      ${sans(x + 30 * u + t, ty + t / 2 - 2 * u, "Photo", 26 * u, PAPER)}
      ${mono(x + 30 * u + t, ty + t / 2 + 24 * u, "UNTOUCHED", 15 * u, PAPER, 0.7)}`;
  }
  const ix = x + 14 * u, mx = ix + t + 12 * u;
  return `<rect x="${x}" y="${y}" width="${w}" height="${rowH}" rx="${10 * u}" fill="#1F8564" opacity="0.55"/>
    <rect x="${ix}" y="${ty}" width="${t}" height="${t}" rx="${6 * u}" fill="#000" opacity="0.35"/>
    <circle cx="${ix + t / 2}" cy="${ty + t / 2}" r="${t * 0.26}" fill="none" stroke="${PAPER}" stroke-width="${2.5 * u}"/>
    <path d="M ${ix + t / 2} ${ty + t * 0.24} A ${t * 0.26} ${t * 0.26} 0 0 1 ${ix + t / 2} ${ty + t * 0.76} Z" fill="${PAPER}"/>
    <rect x="${mx}" y="${ty}" width="${t}" height="${t}" fill="#FFF"/>
    <rect x="${mx - 4 * u}" y="${ty - 4 * u}" width="${t + 8 * u}" height="${t + 8 * u}" fill="none"
          stroke="${BRASS}" stroke-width="${3 * u}" opacity="${ring}"/>
    ${sans(mx + t + 18 * u, ty + t / 2 - 2 * u, "Grayscale", 26 * u, PAPER)}
    ${mono(mx + t + 18 * u, ty + t / 2 + 24 * u, "ADJUSTMENT", 15 * u, BRASS)}`;
}

function adjustStage(frame, ctx, u, gx, gy, w, h) {
  // The picture on the left goes grey under a wipe; the stack on the right gains the layer.
  const T = ctx.durationInFrames;
  const pw = w * 0.6, ph = h, px = gx, py = gy;
  const arrive = interpolate(frame, [0.04 * T, 0.12 * T], [0, 1], { easing: Easing.outCubic, clamp: true });
  const wipe = interpolate(frame, [0.17 * T, 0.37 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const ring = interpolate(frame, [0.6 * T, 0.66 * T], [0, 1], { clamp: true })
    * (0.65 + 0.35 * Math.cos(frame / 5));
  const lx = gx + pw + 30 * u, lw = w - pw - 30 * u;
  const rowY = gy + 40 * u;
  return `<defs>${GREY_FILTER}
      <clipPath id="dr-sp-p"><rect x="${px}" y="${py}" width="${pw}" height="${ph}"/></clipPath>
      <clipPath id="dr-sp-wipe"><rect x="${px}" y="${py}" width="${pw}" height="${ph * wipe}"/></clipPath>
    </defs>
    <g clip-path="url(#dr-sp-p)">${scene(px, py, pw, ph, "c")}
      <g clip-path="url(#dr-sp-wipe)"><g filter="url(#dr-sp-grey)">${scene(px, py, pw, ph, "g")}</g></g>
      <rect x="${px}" y="${py + ph * wipe - 1.5 * u}" width="${pw}" height="${3 * u}" fill="${BRASS}"
            opacity="${wipe > 0 && wipe < 1 ? 1 : 0}"/>
    </g>${frameRect(px, py, pw, ph, u)}
    ${mono(lx, rowY - 16 * u, "LAYERS", 16 * u, PAPER, 0.6)}
    <g opacity="${arrive}" transform="translate(${(1 - arrive) * 40 * u} 0)">${layerRow(u, lx, rowY, lw, "adjust", ring, "a")}</g>
    <g transform="translate(0 ${(arrive) * 0})">${layerRow(u, lx, rowY + 96 * u, lw, "photo", 0, "b")}</g>
    ${mono(lx, gy + h - 70 * u, "ITS MASK IS WHITE:", 16 * u, BRASS, ring > 0 ? 1 : 0)}
    ${mono(lx, gy + h - 44 * u, "THE CHANGE SHOWS EVERYWHERE", 16 * u, BRASS, ring > 0 ? 1 : 0)}`;
}

function brushPath(x, y, w, h) {
  return BRUSH.map(([fx, fy], i) => `${i ? "L" : "M"} ${x + fx * w} ${y + fy * h}`).join(" ");
}

function brushLength(w, h) {
  let total = 0;
  for (let i = 1; i < BRUSH.length; i++) {
    total += Math.hypot((BRUSH[i][0] - BRUSH[i - 1][0]) * w, (BRUSH[i][1] - BRUSH[i - 1][1]) * h);
  }
  return total;
}

function brushPoint(x, y, w, h, share) {
  // The point `share` of the way along the brush's path.
  let left = share * brushLength(w, h);
  for (let i = 1; i < BRUSH.length; i++) {
    const ax = BRUSH[i - 1][0] * w, ay = BRUSH[i - 1][1] * h, bx = BRUSH[i][0] * w, by = BRUSH[i][1] * h;
    const s = Math.hypot(bx - ax, by - ay);
    if (left <= s || i === BRUSH.length - 1) {
      const k = Math.min(1, left / s);
      return [x + ax + (bx - ax) * k, y + ay + (by - ay) * k];
    }
    left -= s;
  }
  return [x, y];
}

function paintStage(frame, ctx, u, gx, gy, w, h) {
  // The brush paints black on the Grayscale layer's mask (shown large on the right), and the
  // van's colour comes back on the left wherever it has passed.
  const T = ctx.durationInFrames;
  const pw = w * 0.6, ph = h, px = gx, py = gy;
  const lx = gx + pw + 30 * u, lw = w - pw - 30 * u, lh = lw * ph / pw;
  const ly = gy + 34 * u;
  const done = interpolate(frame, [0.12 * T, 0.45 * T], [0, 1], { easing: Easing.inOutSine, clamp: true });
  // The Brush's line, timed to the narration's "The Brush paints white".
  const brushLine = interpolate(frame, [0.55 * T, 0.6 * T], [0, 1], { clamp: true });
  const stroke = (x, y, ww, hh) => {
    const length = brushLength(ww, hh);
    return `<path d="${brushPath(x, y, ww, hh)}" fill="none" stroke="#000" stroke-width="${0.15 * hh}"
      stroke-linecap="round" stroke-linejoin="round" stroke-dasharray="${length * done} ${length}"/>`;
  };
  const [cx, cy] = brushPoint(px, py, pw, ph, done);
  const brushing = done > 0 && done < 1;
  return `<defs>${GREY_FILTER}
      <clipPath id="dr-sp-p"><rect x="${px}" y="${py}" width="${pw}" height="${ph}"/></clipPath>
      <mask id="dr-sp-adj" maskUnits="userSpaceOnUse" x="${px}" y="${py}" width="${pw}" height="${ph}">
        <rect x="${px}" y="${py}" width="${pw}" height="${ph}" fill="#FFF"/>${done > 0 ? stroke(px, py, pw, ph) : ""}
      </mask>
    </defs>
    <g clip-path="url(#dr-sp-p)">${scene(px, py, pw, ph, "c")}
      <g mask="url(#dr-sp-adj)"><g filter="url(#dr-sp-grey)">${scene(px, py, pw, ph, "g")}</g></g>
      <circle cx="${cx}" cy="${cy}" r="${0.075 * ph}" fill="none" stroke="${PAPER}" stroke-width="${2 * u}"
              opacity="${brushing ? 0.9 : 0}"/>
    </g>${frameRect(px, py, pw, ph, u)}
    ${mono(lx, ly - 14 * u, "GRAYSCALE  ·  ITS MASK", 16 * u, BRASS)}
    <rect x="${lx}" y="${ly}" width="${lw}" height="${lh}" fill="#FFF"/>
    ${done > 0 ? stroke(lx, ly, lw, lh) : ""}${frameRect(lx, ly, lw, lh, u, 0.5)}
    ${mono(lx, ly + lh + 30 * u, "ERASER  ·  BLACK HIDES", 15 * u, PAPER, 0.85 * Math.min(1, done * 3))}
    ${mono(lx, ly + lh + 56 * u, "BRUSH  ·  WHITE SHOWS", 15 * u, PAPER, 0.85 * brushLine)}
    ${layerRow(u, lx, gy + h - 84 * u, lw, "photo", 0, "p")}`;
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
  const stage = props.stage === "adjust" ? adjustStage : props.stage === "paint" ? paintStage : maskStage;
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
