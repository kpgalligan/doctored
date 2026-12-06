// A Tilt-Shift diagram on dr-raw's card: a drawn city seen from above at sunset, rows of towers
//   receding to a sea horizon. A focus line with its centre cross runs through the middle rows;
//   the blur fades in away from it, nothing within Focus of the line, then growing over
//   Transition to full (tilt_shift_radius in core/src/ops_spatial.rs: radius ·
//   clamp((d − focus·H) / (transition·H), 0, 1)). The blur is the scene drawn again through a
//   Gaussian filter and masked by a vertical gradient: black (no blur) within Focus of the line,
//   ramping to white (full blur) across Transition.
// `marks` are the clip fractions the builder reads from the narration (`mark_words`): the line
// and its cross by "band", the Focus brackets by "Focus", the blur by "Transition". `line`,
// `focus` and `transition` are shares of the picture's height, as the filter's are.
export const meta = { name: "Doctored tilt-shift", durationInFrames: 300 };

export const schema = {
  title:      { type: "string", default: "TILT-SHIFT" },
  footer:     { type: "string", default: "" },
  marks:      { type: "string", default: "" },
  line:       { type: "number", default: 0.66, min: 0.1, max: 0.9 },
  focus:      { type: "number", default: 0.07, min: 0, max: 0.5 },
  transition: { type: "number", default: 0.16, min: 0, max: 0.5 },
  x:          { type: "number", default: 434 },
  y:          { type: "number", default: 175 },
  size:       { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:    { type: "boolean", default: true },
  fade_out:   { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const HORIZON = 0.4;  // the sea's far edge, as a share of the picture's height
const TOWERS = ["#3A2F2B", "#5A4436", "#7A5A44", "#C9A27A", "#E2C49B", "#2B2A2E", "#8E6E55", "#B98B62"];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// A fixed pseudo-random sequence, so every frame draws the same city.
function random(seed) {
  let s = seed;
  return () => {
    s = (s * 16807) % 2147483647;
    return (s - 1) / 2147483646;
  };
}

// The city: a sunset sky, the sea, and rows of towers that grow toward the viewer. Each tower
// has lit windows, the fine detail the blur takes away.
function scene(x, y, w, h, id) {
  const rand = random(7);
  let towers = "";
  const rows = 9;
  for (let r = 0; r < rows; r++) {
    const t = r / (rows - 1);                    // 0 far, 1 near
    const base = y + h * (HORIZON + 0.08 + t * 0.62);
    const scale = 0.25 + t * t * 1.6;            // nearer rows are bigger
    const tw = w * 0.035 * scale;
    let cx = x - rand() * tw;
    while (cx < x + w) {
      const bw = tw * (0.7 + rand() * 0.8);
      const bh = h * 0.06 * scale * (0.8 + rand() * 1.6);
      const fill = TOWERS[Math.floor(rand() * TOWERS.length)];
      // Down to the picture's foot, so a nearer row covers it and no sea shows between rows.
      towers += `<rect x="${cx}" y="${base - bh}" width="${bw}" height="${y + h - base + bh}" fill="${fill}"/>`;
      // Windows: a grid of small lit squares on the tower's face.
      const cell = Math.max(3, bw / 5);
      for (let wy = base - bh + cell * 0.6; wy < base - cell * 0.4; wy += cell) {
        for (let wx = cx + cell * 0.6; wx < cx + bw - cell * 0.6; wx += cell) {
          if (rand() < 0.45) {
            towers += `<rect x="${wx}" y="${wy}" width="${cell * 0.4}" height="${cell * 0.4}" fill="#FFD9A0" opacity="0.8"/>`;
          }
        }
      }
      cx += bw + tw * 0.12;
    }
  }
  return `<defs><linearGradient id="dr-ts-sky-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#5E7F99"/><stop offset="0.55" stop-color="#F1D9B8"/>
      <stop offset="1" stop-color="#F4B66A"/></linearGradient></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h * HORIZON}" fill="url(#dr-ts-sky-${id})"/>
    <rect x="${x}" y="${y + h * HORIZON}" width="${w}" height="${h * (1 - HORIZON)}" fill="#3B4A55"/>
    ${towers}`;
}

function tiltStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mLine, mFocus, mBlur] = marksOf(props, [0.08, 0.36, 0.62]);
  const line = interpolate(frame, [mLine * T, (mLine + 0.08) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const brackets = interpolate(frame, [mFocus * T, (mFocus + 0.08) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const blur = interpolate(frame, [mBlur * T, (mBlur + 0.16) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const ly = gy + h * props.line, f = h * props.focus, t = h * props.transition;
  // The mask's ramp, as offsets along the picture's height: white is full blur.
  const off = (v) => Math.min(1, Math.max(0, v / h));
  const stops = [[0, 1], [off(ly - gy - f - t), 1], [off(ly - gy - f), 0], [off(ly - gy + f), 0],
    [off(ly - gy + f + t), 1], [1, 1]]
    .map(([o, v]) => `<stop offset="${o}" stop-color="${v ? "#FFF" : "#000"}"/>`).join("");
  const dash = (yy, opacity) => `<line x1="${gx}" y1="${yy}" x2="${gx + w}" y2="${yy}" stroke="${PAPER}"
      stroke-width="${2 * u}" stroke-dasharray="${10 * u} ${8 * u}" opacity="${opacity}"/>`;
  const cx = gx + w / 2;
  const cross = `<path d="M ${cx - 16 * u} ${ly} L ${cx + 16 * u} ${ly} M ${cx} ${ly - 16 * u} L ${cx} ${ly + 16 * u}"
      stroke="${INK}" stroke-opacity="0.6" stroke-width="${6 * u}"/>
    <path d="M ${cx - 16 * u} ${ly} L ${cx + 16 * u} ${ly} M ${cx} ${ly - 16 * u} L ${cx} ${ly + 16 * u}"
      stroke="${PAPER}" stroke-width="${2.5 * u}"/>`;
  // The Focus brackets on the right edge: the band's half-width each side of the line.
  const bx = gx + w - 30 * u;
  const bracket = `<path d="M ${bx} ${ly - f} L ${bx + 14 * u} ${ly - f} L ${bx + 14 * u} ${ly + f} L ${bx} ${ly + f}"
      fill="none" stroke="${BRASS}" stroke-width="${3 * u}"/>`;
  const caption = blur > 0.02 ? "TRANSITION: HOW FAR THE BLUR TAKES TO REACH FULL"
    : brackets > 0.05 ? "FOCUS: HOW FAR FROM THE LINE STAYS SHARP" : "A SHARP BAND ALONG A LINE";
  return `<defs>
      <clipPath id="dr-ts-pic"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath>
      <filter id="dr-ts-blur" x="0" y="0" width="1" height="1" filterUnits="objectBoundingBox">
        <feGaussianBlur stdDeviation="${9 * u}"/></filter>
      <linearGradient id="dr-ts-ramp" gradientUnits="userSpaceOnUse" x1="0" y1="${gy}" x2="0" y2="${gy + h}">${stops}</linearGradient>
      <mask id="dr-ts-mask" maskUnits="userSpaceOnUse" x="${gx}" y="${gy}" width="${w}" height="${h}">
        <rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="url(#dr-ts-ramp)"/></mask>
    </defs>
    <g clip-path="url(#dr-ts-pic)">${scene(gx, gy, w, h, "s")}
      <g mask="url(#dr-ts-mask)" opacity="${blur}"><g filter="url(#dr-ts-blur)">${scene(gx, gy, w, h, "b")}</g></g>
      <rect x="${gx}" y="${ly - f}" width="${w}" height="${2 * f}" fill="${BRASS}" opacity="${0.12 * brackets}"/>
      ${dash(ly - f, 0.7 * brackets)}${dash(ly + f, 0.7 * brackets)}
      ${dash(ly - f - t, 0.35 * blur)}${dash(ly + f + t, 0.35 * blur)}
      <line x1="${gx}" y1="${ly}" x2="${gx + (w * line)}" y2="${ly}" stroke="${PAPER}" stroke-width="${2.5 * u}"
        opacity="${line}"/>
      <g opacity="${line}">${cross}</g>
      <g opacity="${brackets}">${bracket}</g>
    </g>
    <rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.35"
      stroke-width="${1.5 * u}"/>
    ${mono(gx + w / 2, gy + h + 34 * u, caption, 17 * u, PAPER, 0.85 * line, "middle")}`;
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const size = props.size * u, pad = 26 * u, header = 54 * u, footer = 44 * u;
  const x0 = props.x * u, y0 = props.y * u;
  const w = size, h = size * 0.62;
  const boxW = w + pad * 2, boxH = header + h + footer + pad * 0.5 + 40 * u;
  const gx = x0 + pad, gy = y0 + header;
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
      ${tiltStage(frame, props, ctx, u, gx, gy, w, h)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
