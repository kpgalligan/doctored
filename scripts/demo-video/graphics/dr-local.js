// A RAW local-adjustment diagram on dr-raw's card: a drawn courtyard at night, a floodlight
// glaring on a brick wall above a dark garden, in one of two stages.
//   mask    — an oval is dragged over the glare, the red overlay fills it (the Develop card's
//             effective mask overlay, red at 40 %), then an Exposure slider moves down and only
//             the wall inside the oval darkens; the legend reads MASK: WHERE, SETTINGS: HOW MUCH,
//             OUTSIDE: UNCHANGED.
//   tools   — three small frames, one per way the card draws a mask: RADIAL (a drag from corner
//             to corner makes a soft oval), LINEAR (a drag makes a fade, empty where it starts and
//             full where it ends), BRUSH (a stroke adds, a second one subtracts).
// `marks` (the builder's `mark_words`) gives the clip fractions where each stage's steps start.
export const meta = { name: "Doctored RAW locals", durationInFrames: 300 };

export const schema = {
  stage:    { type: "enum", default: "mask", options: ["mask", "tools"] },
  title:    { type: "string", default: "LOCAL ADJUSTMENTS" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", RED = "255, 59, 48";

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// The courtyard: a brick wall with a floodlight's glare at the top, a dark garden below, an
// orange inflatable at the left and a green one at the right. `look.wall` (0…1) darkens the wall
// inside `oval` (and only there), `look.garden` (0…1) lifts the garden.
function yard(x, y, w, h, id, look = { wall: 0, garden: 0 }, oval = null) {
  const P = (fx, fy) => `${x + fx * w} ${y + fy * h}`;
  let bricks = "";
  for (let r = 0; r < 9; r++) {
    bricks += `<path d="M ${P(0, 0.065 * (r + 1))} L ${P(1, 0.065 * (r + 1))}" stroke="#2B1712"
      stroke-width="${0.003 * w}" opacity="0.7"/>`;
  }
  return `<defs>
      <radialGradient id="dr-lc-glare-${id}"><stop offset="0" stop-color="#FFFFFF" stop-opacity="0.95"/>
        <stop offset="0.45" stop-color="#F3E7DC" stop-opacity="0.55"/>
        <stop offset="1" stop-color="#F3E7DC" stop-opacity="0"/></radialGradient>
      <clipPath id="dr-lc-c-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath>
      ${oval ? `<clipPath id="dr-lc-oval-${id}"><ellipse cx="${oval.cx}" cy="${oval.cy}" rx="${oval.rx}"
        ry="${oval.ry}"/></clipPath>` : ""}
    </defs>
    <g clip-path="url(#dr-lc-c-${id})">
      <rect x="${x}" y="${y}" width="${w}" height="${0.64 * h}" fill="#5A2E22"/>${bricks}
      <ellipse cx="${x + 0.56 * w}" cy="${y + 0.3 * h}" rx="${0.26 * w}" ry="${0.3 * h}"
        fill="url(#dr-lc-glare-${id})"/>
      ${oval ? `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#1A0E0A" opacity="${0.55 * look.wall}"
        clip-path="url(#dr-lc-oval-${id})"/>` : ""}
      <rect x="${x + 0.53 * w}" y="${y + 0.14 * h}" width="${0.06 * w}" height="${0.05 * h}" rx="${0.008 * w}"
        fill="#FFFFFF"/>
      <rect x="${x}" y="${y + 0.64 * h}" width="${w}" height="${0.36 * h}" fill="#16200F"/>
      <rect x="${x}" y="${y + 0.64 * h}" width="${w}" height="${0.36 * h}" fill="#6C8F3E"
        opacity="${0.55 * look.garden}"/>
      ${[0.08, 0.3, 0.52, 0.72, 0.92].map((f) => `<ellipse cx="${x + f * w}" cy="${y + 0.86 * h}" rx="${0.1 * w}"
        ry="${0.1 * h}" fill="#0C140A" opacity="${0.9 - 0.45 * look.garden}"/>`).join("")}
      <rect x="${x + 0.27 * w}" y="${y + 0.36 * h}" width="${0.1 * w}" height="${0.42 * h}" rx="${0.04 * w}"
        fill="#F0A24A"/>
      <path d="M ${P(0.26, 0.4)} L ${P(0.32, 0.26)} L ${P(0.38, 0.4)} Z" fill="#E0322B"/>
      <rect x="${x + 0.78 * w}" y="${y + 0.48 * h}" width="${0.07 * w}" height="${0.3 * h}" rx="${0.03 * w}"
        fill="#8DBA3A" opacity="${0.75 + 0.25 * look.garden}"/>
    </g>`;
}

function frame(x, y, w, h, u) {
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}"
    stroke-opacity="0.25" stroke-width="${1.2 * u}"/>`;
}

function slider(x, y, w, label, value, u, opacity = 1) {
  const kx = x + w * (0.5 + 0.5 * value);
  return `<g opacity="${opacity}">${mono(x, y - 14 * u, label, 15 * u, PAPER, 0.75)}
    <rect x="${x}" y="${y - 2 * u}" width="${w}" height="${4 * u}" rx="${2 * u}" fill="${PAPER}" opacity="0.3"/>
    <circle cx="${kx}" cy="${y}" r="${9 * u}" fill="${PAPER}"/></g>`;
}

function maskStage(frameNo, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mOval, mRed, mExposure, mOutside] = marksOf(props, [0.06, 0.28, 0.5, 0.74]);
  const ease = (a, b) => interpolate(frameNo, [a * T, b * T], [0, 1], { easing: Easing.inOutSine, clamp: true });
  const drag = ease(mOval, mOval + 0.12), red = ease(mRed, mRed + 0.06) * (1 - 0.6 * ease(mExposure, mExposure + 0.1));
  const darker = ease(mExposure + 0.02, mExposure + 0.16);
  const pw = w * 0.6, ph = h * 0.84;
  const oval = { cx: gx + 0.56 * pw, cy: gy + 0.3 * ph, rx: 0.24 * pw * drag, ry: 0.27 * ph * drag };
  const ring = drag > 0 ? `<ellipse cx="${oval.cx}" cy="${oval.cy}" rx="${oval.rx}" ry="${oval.ry}" fill="none"
      stroke="#FFFFFF" stroke-width="${1.6 * u}" opacity="0.9"/>` : "";
  const overlay = `<defs><radialGradient id="dr-lc-red"><stop offset="0.7" stop-color="rgb(${RED})" stop-opacity="0.4"/>
      <stop offset="1" stop-color="rgb(${RED})" stop-opacity="0"/></radialGradient></defs>
    <ellipse cx="${oval.cx}" cy="${oval.cy}" rx="${0.24 * pw}" ry="${0.27 * ph}" fill="url(#dr-lc-red)"
      opacity="${red}"/>`;
  const legend = [["MASK", "WHERE", ease(mOval, mOval + 0.05)],
    ["SETTINGS", "HOW MUCH", ease(mExposure, mExposure + 0.05)],
    ["OUTSIDE", "UNCHANGED", ease(mOutside, mOutside + 0.05)]];
  const lx = gx + pw + 48 * u;
  const rows = legend.map(([key, text, a], i) => {
    const ly = gy + 0.16 * h + i * 0.24 * h;
    return `${mono(lx, ly, key, 20 * u, BRASS, a)}${mono(lx, ly + 34 * u, text, 17 * u, PAPER, 0.85 * a)}`;
  }).join("");
  return `${yard(gx, gy, pw, ph, "m", { wall: darker, garden: 0 }, { ...oval, rx: 0.24 * pw, ry: 0.27 * ph })}
    ${overlay}${ring}${frame(gx, gy, pw, ph, u)}
    ${slider(gx + 0.1 * pw, gy + ph + 0.11 * h, 0.8 * pw, "EXPOSURE", -0.45 * darker, u, ease(mExposure - 0.04, mExposure))}
    ${rows}`;
}

function toolsStage(frameNo, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mRadial, mLinear, mBrush] = marksOf(props, [0.08, 0.36, 0.62]);
  const ease = (a, b) => interpolate(frameNo, [a * T, b * T], [0, 1], { easing: Easing.inOutSine, clamp: true });
  // The frames and their two label lines (84 u below a frame) sit centred in the card's body,
  // which the mask stage fills: at the top they left a third of the card empty below them.
  const gap = 28 * u, fw = (w - 2 * gap) / 3, fh = fw * 1.05, fy = gy + (h - fh - 84 * u) / 2;
  let out = "";
  const names = [["RADIAL", "DRAG CORNER TO CORNER"], ["LINEAR", "EMPTY → FULL"], ["BRUSH", "ADD · SUBTRACT"]];
  [mRadial, mLinear, mBrush].forEach((m, i) => {
    const fx = gx + i * (fw + gap), shown = ease(m - 0.04, m), t = ease(m, m + 0.16);
    let mark = "";
    if (i === 0) {
      const x1 = fx + 0.32 * fw, y1 = fy + 0.06 * fh;
      const x2 = x1 + 0.48 * fw * t, y2 = y1 + 0.5 * fh * t;
      mark = `<ellipse cx="${(x1 + x2) / 2}" cy="${(y1 + y2) / 2}" rx="${(x2 - x1) / 2}" ry="${(y2 - y1) / 2}"
          fill="rgba(${RED}, 0.4)" stroke="#FFFFFF" stroke-width="${1.4 * u}"/>
        <circle cx="${x2}" cy="${y2}" r="${5 * u}" fill="${PAPER}" opacity="${t > 0 && t < 1 ? 1 : 0}"/>`;
    } else if (i === 1) {
      const top = fy + 0.55 * fh, len = 0.4 * fh * t;
      mark = `<defs><linearGradient id="dr-lc-lin" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="rgb(${RED})" stop-opacity="0"/>
          <stop offset="1" stop-color="rgb(${RED})" stop-opacity="0.45"/></linearGradient></defs>
        <rect x="${fx}" y="${top}" width="${fw}" height="${Math.max(0.1, len)}" fill="url(#dr-lc-lin)"/>
        <rect x="${fx}" y="${top + len}" width="${fw}" height="${Math.max(0, fy + fh - top - len)}"
          fill="rgba(${RED}, 0.45)" opacity="${t > 0 ? 1 : 0}"/>
        <path d="M ${fx + 0.5 * fw} ${top} L ${fx + 0.5 * fw} ${top + len}" stroke="#FFFFFF" stroke-width="${1.6 * u}"
          opacity="${t > 0 ? 0.9 : 0}"/>`;
    } else {
      const add = ease(m, m + 0.14), sub = ease(m + 0.18, m + 0.3);
      const path = `M ${fx + 0.68 * fw} ${fy + 0.5 * fh} L ${fx + 0.88 * fw} ${fy + 0.92 * fh}`;
      const length = Math.hypot(0.2 * fw, 0.42 * fh);
      // Subtract: a second stroke across the first takes its coverage away (a mask hole).
      const across = `M ${fx + 0.6 * fw} ${fy + 0.76 * fh} L ${fx + 0.98 * fw} ${fy + 0.7 * fh}`;
      const acrossLength = Math.hypot(0.38 * fw, 0.06 * fh);
      mark = `<defs><mask id="dr-lc-sub" maskUnits="userSpaceOnUse" x="${fx}" y="${fy}" width="${fw}" height="${fh}">
          <rect x="${fx}" y="${fy}" width="${fw}" height="${fh}" fill="#FFF"/>
          <path d="${across}" stroke="#000" stroke-width="${0.09 * fh}" stroke-linecap="round" fill="none"
            stroke-dasharray="${acrossLength * sub} ${acrossLength * 2}"/></mask></defs>
        <path d="${path}" stroke="rgba(${RED}, 0.45)" stroke-width="${0.16 * fw}" stroke-linecap="round"
          fill="none" stroke-dasharray="${length * add} ${length * 2}" mask="url(#dr-lc-sub)"/>`;
    }
    out += `<g opacity="${shown}">${yard(fx, fy, fw, fh, `t${i}`)}${mark}${frame(fx, fy, fw, fh, u)}
      ${mono(fx, fy + fh + 44 * u, names[i][0], 20 * u, BRASS)}
      ${mono(fx, fy + fh + 76 * u, names[i][1], 15 * u, PAPER, 0.8)}</g>`;
  });
  return out;
}

export function render(frameNo, props, ctx) {
  const u = ctx.height / 1080;
  const size = props.size * u, pad = 26 * u, header = 54 * u, footer = 44 * u;
  const x0 = props.x * u, y0 = props.y * u;
  const w = size, h = size * 0.62;
  const boxW = w + pad * 2, boxH = header + h + footer + pad * 0.5;
  const gx = x0 + pad, gy = y0 + header;
  const fadeIn = props.fade_in ? interpolate(frameNo, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out
    ? interpolate(frameNo, [ctx.durationInFrames - 9, ctx.durationInFrames - 1], [1, 0], { clamp: true })
    : 1;
  const stage = props.stage === "tools" ? toolsStage : maskStage;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frameNo, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
