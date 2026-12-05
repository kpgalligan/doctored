// The closing card: the app's mark, its name and its line. It fades in over the last of
// the recording.
export const meta = { name: "Doctored outro", durationInFrames: 120 };

export const schema = {
  line: { type: "string", default: "Fixing Pixels." },
  next: { type: "string", default: "" },
};

const INK = "#101915", PAPER = "#FBF8F1", TEAL = "#1F8564", BRASS = "#F2C14E", EMBER = "#F4653F";

// The app icon, as dr-title.js draws it (that file says where it comes from).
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
  const cx = ctx.width / 2;
  const fade = interpolate(frame, [0, 14], [0, 1], { clamp: true });
  const draw = interpolate(frame, [8, 30], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const show = (delay) => interpolate(frame, [delay, delay + 12], [0, 1], { clamp: true });
  return svg(ctx, `
    <g opacity="${fade}">
      <rect width="${ctx.width}" height="${ctx.height}" fill="${INK}"/>
      ${mark(cx, 400 * u, 190 * u, draw)}
      <text x="${cx}" y="${650 * u}" text-anchor="middle" font-family="'Darker Grotesque'" font-weight="900"
            font-size="${120 * u}" fill="${PAPER}" opacity="${show(10)}">Doctored</text>
      <text x="${cx}" y="${722 * u}" text-anchor="middle" font-family="'Source Sans 3'" font-weight="400"
            font-size="${40 * u}" fill="#d9d5cb" opacity="${show(16)}">${escapeXml(props.line)}</text>
      <text x="${cx}" y="${880 * u}" text-anchor="middle" font-family="'IBM Plex Mono'" font-weight="500"
            font-size="${24 * u}" letter-spacing="${4 * u}" fill="${BRASS}"
            opacity="${props.next ? show(24) : 0}">${escapeXml(props.next)}</text>
    </g>`);
}
