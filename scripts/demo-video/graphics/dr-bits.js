// Bit depth on the house card, as tone ramps: each row a plot of a smooth gradient's levels from
// left to right over the bar of colour they make.
//   round  — an 8-bit and a 16-bit row: darkening squeezes the gradient into a few 8-bit levels,
//            brightening it back leaves those levels as bands, and the 16-bit row stays smooth.
//   white  — a 16-bit and a float row: brightening pushes the ramp past WHITE (the 16-bit row is
//            cut flat there and marked red, as Show Clipping marks it; the float row runs on),
//            and darkening back leaves the 16-bit row flat grey while the float ramp returns.
// `marks` (the builder's `mark_words`) gives the clip fractions where each step starts: three for
// each stage (round: darken, brighten, 16 bits; white: brighten, clipped, float). The plots are
// illustrations: their steps and stops are enlarged to read at 1080p.
export const meta = { name: "Doctored bit depth", durationInFrames: 300 };

export const schema = {
  stage:    { type: "enum", default: "round", options: ["round", "white"] },
  title:    { type: "string", default: "BIT DEPTH" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", CLIP = "#E5484D";
// The bar's colours, dark to bright: a dusk-to-sunset sky.
const SKY = [[20, 32, 43], [86, 120, 150], [244, 201, 142]];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.12}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

const lerp = (a, b, t) => a + (b - a) * t;
const clamp01 = (v) => Math.min(1, Math.max(0, v));

function sky(v) {
  const t = clamp01(v) * 2, i = Math.min(1, Math.floor(t)), f = t - i;
  const [a, b] = [SKY[i], SKY[i + 1]];
  return `rgb(${a.map((c, k) => Math.round(lerp(c, b[k], f))).join(",")})`;
}

// One row: its label at the left, a plot of `level(x)` (x and the level 0-1 of the row's range,
// `top` the level drawn at the plot's top edge) and the bar of colours under it. `white` draws
// the WHITE line at level 1; `clipped` marks the bar red where a level sits at white.
function row(gx, y, w, h, u, label, sub, level, opts = {}) {
  const lw = 190 * u, px = gx + lw, pw = w - lw, ph = h * 0.64, barH = h * 0.2;
  const top = opts.top || 1, Y = (v) => y + ph - (Math.min(v, top) / top) * ph;
  const n = 360;
  let pts = "", bar = "", marks = "";
  for (let i = 0; i <= n; i++) {
    const x = i / n, v = level(x);
    pts += `${px + x * pw},${Y(v)} `;
  }
  // The bar is one gradient sampled at `segs` points (segment rects left hairline seams), and
  // the clipped marks one rect per run of samples at white.
  const segs = 240, by = y + ph + 10 * u, id = opts.id || "dr-bits-bar";
  let stops = "", run = -1;
  for (let i = 0; i <= segs; i++) {
    const v = level(i / segs);
    stops += `<stop offset="${i / segs}" stop-color="${sky(v)}"/>`;
    const lit = opts.clipped && v >= 0.999 && i < segs;
    if (lit && run < 0) run = i;
    if (!lit && run >= 0) {
      marks += `<rect x="${px + (run / segs) * pw}" y="${by}" width="${((i - run) / segs) * pw}" height="${barH}" fill="${CLIP}" opacity="${opts.clipped}"/>`;
      run = -1;
    }
  }
  bar = `<defs><linearGradient id="${id}" x1="0" x2="1" y1="0" y2="0">${stops}</linearGradient></defs>
    <rect x="${px}" y="${by}" width="${pw}" height="${barH}" fill="url(#${id})"/>`;
  let ceiling = "";
  if (opts.white) {
    const wy = Y(1);
    ceiling = `<line x1="${px}" y1="${wy}" x2="${px + pw}" y2="${wy}" stroke="${PAPER}" stroke-opacity="0.55"
        stroke-width="${1.5 * u}" stroke-dasharray="${7 * u} ${5 * u}"/>
      ${mono(px + pw - 6 * u, wy - 8 * u, "WHITE", 14 * u, PAPER, 0.7, "end")}`;
    if (opts.past) {
      ceiling += `<rect x="${px}" y="${y}" width="${pw}" height="${wy - y}" fill="${BRASS}" opacity="${0.1 * opts.past}"/>
        ${mono(px + 10 * u, y + 20 * u, "PAST WHITE", 14 * u, BRASS, 0.9 * opts.past)}`;
    }
  }
  return `<g opacity="${opts.opacity === undefined ? 1 : opts.opacity}">
    ${mono(gx, y + ph * 0.42, label, 22 * u, BRASS)}
    ${mono(gx, y + ph * 0.42 + 30 * u, sub, 15 * u, PAPER, 0.7)}
    <rect x="${px}" y="${y}" width="${pw}" height="${ph}" fill="#000000" opacity="0.3"/>
    ${ceiling}
    <polyline points="${pts}" fill="none" stroke="${opts.stroke || PAPER}" stroke-width="${3 * u}"
      stroke-linejoin="round"/>
    ${bar}${marks}
  </g>`;
}

const steps = (v, levels) => Math.round(clamp01(v) * (levels - 1)) / (levels - 1);

function roundStage(T, ease, props, gx, gy, w, h, u) {
  const [mDown, mUp, m16] = marksOf(props, [0.12, 0.42, 0.7]);
  const down = ease(mDown, mDown + 0.1), up = ease(mUp, mUp + 0.1), lit = ease(m16, m16 + 0.06);
  // Darken to 18 % of the range: at 8 bits (drawn as 40 levels) that is 8 levels; brightened
  // back, the 8 levels are bands. At 16 bits nothing visible is lost.
  const k = 0.18;
  const eight = (x) => {
    const dark = steps(x * k, 40);
    const shown = lerp(x, dark, down);
    return up > 0 ? lerp(dark, Math.min(1, dark / k), up) : shown;
  };
  const sixteen = (x) => (up > 0 ? lerp(x * k, x, up) : lerp(x, x * k, down));
  const rh = h / 2.4;
  const caption = up > 0.05 ? "BRIGHTEN 7 STOPS: 8 BITS RETURNS IN BANDS"
    : down > 0.05 ? "DARKEN 7 STOPS: EACH LEVEL ROUNDS" : "ONE SMOOTH GRADIENT";
  return row(gx, gy, w, rh, u, "8 BITS", up > 0.5 ? "BANDS" : "256 LEVELS", eight, { id: "dr-bits-r8" })
    + row(gx, gy + rh * 1.15, w, rh, u, "16 BITS", lit > 0.5 ? "SMOOTH" : "65,536 LEVELS", sixteen,
      { stroke: lit > 0.5 ? BRASS : PAPER, id: "dr-bits-r16" })
    + mono(gx + w / 2, gy + h - 8 * u, caption, 16 * u, PAPER, 0.75, "middle");
}

function whiteStage(T, ease, props, gx, gy, w, h, u) {
  const [mUp, mClip, mFloat] = marksOf(props, [0.1, 0.36, 0.64]);
  const up = ease(mUp, mUp + 0.1), clip = ease(mClip, mClip + 0.06);
  const down = ease(mFloat, mFloat + 0.12);
  // Brighten 3x (drawn for 7 stops), then darken by the same: the 16-bit row is cut at white
  // first, so it comes back flat; the float row keeps every value and returns to its ramp.
  const g = 3, base = (x) => 0.85 * x;
  const sixteen = (x) => {
    const bright = Math.min(1, base(x) * lerp(1, g, up));
    return down > 0 ? lerp(bright, bright / g, down) : bright;
  };
  const float = (x) => {
    const bright = base(x) * lerp(1, g, up);
    return down > 0 ? lerp(bright, bright / g, down) : bright;
  };
  const rh = h / 2.4;
  const caption = down > 0.05 ? "DARKEN 7 STOPS: FLAT GREY AT 16 BITS, THE RAMP IN FLOAT"
    : up > 0.05 ? "BRIGHTEN 7 STOPS: PAST WHITE" : "ONE SMOOTH GRADIENT";
  return row(gx, gy, w, rh, u, "16 BITS", clip > 0.5 ? "CLIPPED" : "", sixteen,
      { white: true, top: 2.7, clipped: clip * (1 - down), stroke: PAPER, id: "dr-bits-w16" })
    + row(gx, gy + rh * 1.15, w, rh, u, "32-BIT", "FLOAT", float,
      { white: true, top: 2.7, past: up * (1 - down), stroke: down > 0.5 ? BRASS : PAPER,
        id: "dr-bits-wf" })
    + mono(gx + w / 2, gy + h - 8 * u, caption, 16 * u, PAPER, 0.75, "middle");
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080, T = ctx.durationInFrames;
  const ease = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const size = props.size * u, pad = 26 * u, header = 54 * u, footer = 44 * u;
  const x0 = props.x * u, y0 = props.y * u;
  const w = size, h = size * 0.62;
  const boxW = w + pad * 2, boxH = header + h + footer + pad * 0.5;
  const gx = x0 + pad, gy = y0 + header;
  const stage = props.stage === "white" ? whiteStage : roundStage;
  const body = stage(T, ease, props, gx, gy, w, h, u);
  const fadeIn = props.fade_in ? interpolate(frame, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out
    ? interpolate(frame, [ctx.durationInFrames - 9, ctx.durationInFrames - 1], [1, 0], { clamp: true })
    : 1;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${body}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
