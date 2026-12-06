// A Puppet Warp diagram on dr-raw's card: a bar covered by a triangle mesh, pinned and bent.
//   The mesh draws itself over the bar, two pins drop onto its left half, and a third pin on the
//   right end is dragged up: the bar bends after the second pin and its end stays straight, as
//   the as-rigid-as-possible solve keeps each part's shape (PuppetWarpSession). The bend is
//   drawn, not solved: past the middle pin the centreline turns along a circular arc, and each
//   column of the mesh turns with its tangent, so the bar keeps its length and thickness.
// `marks` are the clip fractions the builder reads from the narration (`mark_words`): the mesh
// by "mesh", the pins by "Pins", the drag by "drag one". `bend` is how far, in degrees, the
// drag turns the bar past the middle pin.
export const meta = { name: "Doctored puppet", durationInFrames: 300 };

export const schema = {
  title:    { type: "string", default: "PUPPET WARP" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  bend:     { type: "number", default: 75, min: 0, max: 120 },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", RUST = "#B5583A";
const COLS = 28, ROWS = 3;                 // the mesh: columns along the bar, rows across it
const PINS = [0.12, 0.46], END = 0.9;      // the held pins and the dragged one, along the bar

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// The bent bar's centreline at s (0-1 along it) and its tangent angle a (the tangent is
// (cos a, sin a), y down): flat up to the middle pin, then a circular arc turning up by `turn`
// radians over the stretch to the dragged pin, then straight on along the arc's last tangent.
// Every point keeps its distance along the bar, so the bar bends without stretching.
function centre(s, len, turn) {
  const d = (s - PINS[1]) * len, arc = (END - PINS[1]) * len;
  if (d <= 0 || turn <= 1e-4) return { x: s * len, y: 0, a: 0 };
  const k = turn / arc, along = Math.min(d, arc);
  let x = PINS[1] * len + Math.sin(k * along) / k, y = -(1 - Math.cos(k * along)) / k;
  if (d > arc) {
    x += Math.cos(turn) * (d - arc);
    y -= Math.sin(turn) * (d - arc);
  }
  return { x, y, a: -k * along };
}

function puppetStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mMesh, mPins, mDrag] = marksOf(props, [0.06, 0.32, 0.56]);
  const mesh = interpolate(frame, [mMesh * T, (mMesh + 0.12) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const pin = (i) => interpolate(frame, [(mPins + i * 0.06) * T, (mPins + i * 0.06 + 0.04) * T],
    [0, 1], { easing: Easing.outBack, clamp: true });
  const grab = interpolate(frame, [mDrag * T, (mDrag + 0.04) * T], [0, 1], { clamp: true });
  const drag = interpolate(frame, [(mDrag + 0.05) * T, (mDrag + 0.26) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const len = w * 0.86, thick = h * 0.16;
  const ox = gx + (w - len) / 2 - w * 0.04, oy = gy + h * 0.74;
  const lift = props.bend * Math.PI / 180 * drag;
  // Each vertex: column i along the bar, row j across it, offset along the column's normal.
  const vertex = (i, j) => {
    const c = centre(i / COLS, len, lift);
    const off = (j / ROWS - 0.5) * thick;
    return [ox + c.x - Math.sin(c.a) * off, oy + c.y + Math.cos(c.a) * off];
  };
  let outline = "", lines = "";
  const top = [], bottom = [];
  for (let i = 0; i <= COLS; i++) { top.push(vertex(i, 0)); bottom.push(vertex(i, ROWS)); }
  outline = [...top, ...bottom.reverse()].map((p, k) => `${k ? "L" : "M"} ${p[0]} ${p[1]}`).join(" ") + " Z";
  // The mesh draws itself from left to right as `mesh` rises.
  const shown = Math.round(COLS * mesh);
  for (let i = 0; i < shown; i++) {
    for (let j = 0; j < ROWS; j++) {
      const a = vertex(i, j), b = vertex(i + 1, j), c = vertex(i, j + 1), d = vertex(i + 1, j + 1);
      lines += `M ${a[0]} ${a[1]} L ${b[0]} ${b[1]} L ${d[0]} ${d[1]} L ${c[0]} ${c[1]} Z
        M ${a[0]} ${a[1]} L ${d[0]} ${d[1]} `;
    }
  }
  const dot = (s, fill, scale) => {
    if (scale <= 0) return "";
    const c = centre(s, len, lift), r = 11 * u * scale;
    return `<circle cx="${ox + c.x}" cy="${oy + c.y}" r="${r}" fill="${fill}" stroke="${PAPER}"
      stroke-width="${3 * u}"/>`;
  };
  // The pointer that drags the third pin: it arrives at the pin, then carries it up.
  const end = centre(END, len, lift);
  const px = ox + end.x + 6 * u, py = oy + end.y + 6 * u;
  const pointer = grab > 0 ? `<path d="M ${px} ${py} l 0 ${34 * u} l ${9 * u} ${-8 * u} l ${7 * u} ${15 * u}
      l ${6 * u} ${-3 * u} l ${-7 * u} ${-15 * u} l ${12 * u} 0 Z" fill="${PAPER}" stroke="${INK}"
      stroke-width="${2 * u}" stroke-linejoin="round" opacity="${grab}"/>` : "";
  const caption = drag > 0.02 ? "DRAG ONE: THE REST BENDS AROUND THE OTHERS"
    : pin(0) > 0.05 ? "PINS HOLD THE MESH WHERE THEY SIT" : "A MESH COVERS THE LAYER'S PIXELS";
  return `<path d="${outline}" fill="${RUST}" opacity="0.92"/>
    <path d="${lines}" fill="none" stroke="${PAPER}" stroke-opacity="${0.55 * mesh}" stroke-width="${1.4 * u}"
      stroke-linejoin="round"/>
    ${dot(PINS[0], BRASS, pin(0))}${dot(PINS[1], BRASS, pin(1))}
    ${dot(END, grab > 0 ? INK : BRASS, Math.max(pin(2), grab))}
    ${pointer}
    ${mono(gx + w / 2, gy + h * 0.97, caption, 17 * u, PAPER, 0.8 * mesh, "middle")}`;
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
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${puppetStage(frame, props, ctx, u, gx, gy, w, h)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
