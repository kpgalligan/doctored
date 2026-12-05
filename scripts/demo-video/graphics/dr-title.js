// The opening card of a Doctored feature video: the app's mark, the series kicker, the
// feature's name and a one-line description. Opaque, and it fades out as a whole over its
// last frames so what follows dissolves in.
export const meta = { name: "Doctored title", durationInFrames: 150 };

export const schema = {
  kicker:   { type: "string", default: "ADJUSTMENT LAYERS" },
  title:    { type: "string", default: "Curves" },
  subtitle: { type: "string", default: "Reshape contrast and colour without touching a pixel." },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", TEAL = "#1F8564", BRASS = "#F2C14E", EMBER = "#F4653F";

// The app icon (app/Assets.xcassets/AppIcon.appiconset), in its 1024-unit drawing: a cream
// tile, a brass-over-teal panel and the ember pulse line across it. `t` 0–1 draws the line.
// dr-outro.js keeps the same function.
const PULSE = [[100, 540], [342, 540], [397, 440], [456, 660], [535, 298], [612, 700], [664, 540], [924, 540]];
function mark(cx, cy, side, t) {
  const k = side / 824, ox = cx - 512 * k, oy = cy - 512 * k;
  const p = (x, y) => `${ox + x * k} ${oy + y * k}`;
  let length = 0;
  for (let i = 1; i < PULSE.length; i++) {
    length += Math.hypot(PULSE[i][0] - PULSE[i - 1][0], PULSE[i][1] - PULSE[i - 1][1]) * k;
  }
  const line = PULSE.map(([x, y], i) => `${i ? "L" : "M"} ${p(x, y)}`).join(" ");
  return `<g>
    <rect x="${ox + 100 * k}" y="${oy + 100 * k}" width="${824 * k}" height="${824 * k}" rx="${210 * k}" fill="${PAPER}"/>
    <rect x="${ox + 222 * k}" y="${oy + 272 * k}" width="${580 * k}" height="${268 * k}" fill="${BRASS}"/>
    <rect x="${ox + 222 * k}" y="${oy + 540 * k}" width="${580 * k}" height="${212 * k}" fill="${TEAL}"/>
    <path d="${line}" fill="none" stroke="${EMBER}" stroke-width="${60 * k}" stroke-linejoin="round"
          stroke-linecap="butt" stroke-dasharray="${length} ${length}" stroke-dashoffset="${length * (1 - t)}"/>
  </g>`;
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const left = 150 * u;
  const draw = interpolate(frame, [4, 26], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const rise = (delay) => interpolate(frame, [delay, delay + 16], [28 * u, 0],
    { easing: Easing.outCubic, clamp: true });
  const show = (delay) => interpolate(frame, [delay, delay + 12], [0, 1], { clamp: true });
  const out = props.fade_out
    ? interpolate(frame, [ctx.durationInFrames - 16, ctx.durationInFrames - 1], [1, 0], { clamp: true })
    : 1;

  const titleFont = { family: "Darker Grotesque", weight: 900 };
  const size = fitText(props.title, ctx.width - left * 2, titleFont, { min: 80 * u, max: 230 * u });
  const subFont = { family: "Source Sans 3", size: 44 * u, weight: 400 };
  const subLines = wrapText(props.subtitle, ctx.width * 0.62, subFont);
  const titleY = 600 * u;

  return svg(ctx, `
    <g opacity="${out}">
      <rect width="${ctx.width}" height="${ctx.height}" fill="${INK}"/>
      <circle cx="${ctx.width * 0.86}" cy="${ctx.height * 0.2}" r="${520 * u}" fill="${TEAL}" opacity="0.10"/>
      <circle cx="${ctx.width * 0.98}" cy="${ctx.height * 0.72}" r="${380 * u}" fill="${EMBER}" opacity="0.08"/>
      <g opacity="${show(0)}">${mark(left + 56 * u, 300 * u, 112 * u, draw)}</g>
      <text x="${left + 150 * u}" y="${312 * u}" font-family="'IBM Plex Mono'" font-weight="500"
            font-size="${26 * u}" letter-spacing="${5 * u}" fill="${PAPER}" opacity="${0.62 * show(6)}"
            >DOCTORED  ·  ${escapeXml(props.kicker)}</text>
      <g opacity="${show(8)}" transform="translate(0 ${rise(8)})">
        <text x="${left - 6 * u}" y="${titleY}" font-family="'Darker Grotesque'" font-weight="900"
              font-size="${size}" fill="${PAPER}">${escapeXml(props.title)}</text>
      </g>
      <rect x="${left}" y="${titleY + 44 * u}" height="${6 * u}" fill="${BRASS}"
            width="${interpolate(frame, [14, 34], [0, 180 * u], { easing: Easing.outCubic, clamp: true })}"/>
      <g opacity="${show(18)}" transform="translate(0 ${rise(18)})">
        ${textLines(subLines, { x: left, y: titleY + 130 * u, anchor: "start", fill: "#d9d5cb", font: subFont })}
      </g>
    </g>`);
}
