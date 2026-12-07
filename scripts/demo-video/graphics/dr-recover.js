// Recover Unsaved Work on the house card: four stations left to right, each lit as the
// narration reaches it.
//   1 EDITS          — an open photo with unsaved changes (an ember dot).
//   2 RECOVERY COPY  — a copy of it drops into the private recovery folder while a 30 s arc
//                      fills (RecoveryCoordinator's interval: a copy starts about 30 s after the
//                      first change it has not yet saved).
//   3 QUIT           — the app's window goes with a cross; the copy in the folder stays.
//   4 NEXT LAUNCH    — the Recover Unsaved Work window lists the copy, Recover Copy lights and
//                      a new "(Recovered)" photo comes out of it.
// `marks` (the builder's `mark_words`) gives the clip fractions where the four stations light.
export const meta = { name: "Doctored Recover Unsaved Work", durationInFrames: 300 };

export const schema = {
  title:    { type: "string", default: "RECOVER UNSAVED WORK" },
  footer:   { type: "string", default: "FILE  ▸  RECOVER UNSAVED WORK…" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 210 },
  y:        { type: "number", default: 170 },
  width:    { type: "number", default: 1500, min: 1000, max: 1800 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564", EMBER = "#F4653F";
const DIM = 0.2;  // a station before its words

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "middle") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.12}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// A small photo: a dusk sky, a brass sun and a teal hill, `w` wide and 0.7 w tall, centred.
function photo(cx, cy, w, u, opacity = 1, gray = false) {
  const h = 0.7 * w, x = cx - w / 2, y = cy - h / 2;
  const sun = gray ? "#C9C9C9" : BRASS, hill = gray ? "#6E6E6E" : TEAL, sky = gray ? "#3A3A3A" : "#2B3A44";
  return `<g opacity="${opacity}">
    <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${8 * u}" fill="${sky}"/>
    <circle cx="${x + 0.7 * w}" cy="${y + 0.36 * h}" r="${0.11 * w}" fill="${sun}"/>
    <path d="M ${x} ${y + 0.78 * h} Q ${x + 0.3 * w} ${y + 0.42 * h} ${x + 0.62 * w} ${y + 0.7 * h}
      T ${x + w} ${y + 0.6 * h} L ${x + w} ${y + h - 8 * u} Q ${x + w} ${y + h} ${x + w - 8 * u} ${y + h}
      L ${x + 8 * u} ${y + h} Q ${x} ${y + h} ${x} ${y + h - 8 * u} Z" fill="${hill}"/>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${8 * u}" fill="none" stroke="${PAPER}"
      stroke-opacity="0.35" stroke-width="${1.5 * u}"/>
  </g>`;
}

// A window frame with its three title-bar dots around `inner`.
function windowFrame(cx, cy, w, h, u, inner, opacity = 1) {
  const x = cx - w / 2, y = cy - h / 2, bar = 22 * u;
  const dots = [0, 1, 2].map((i) => `<circle cx="${x + (14 + i * 14) * u}" cy="${y + bar / 2}" r="${4 * u}"
    fill="${PAPER}" opacity="0.45"/>`).join("");
  return `<g opacity="${opacity}">
    <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${10 * u}" fill="#1B2621" stroke="${PAPER}"
      stroke-opacity="0.3" stroke-width="${1.5 * u}"/>${dots}${inner}</g>`;
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const T = ctx.durationInFrames;
  const W = props.width * u, pad = 30 * u, header = 58 * u, footer = 48 * u, body = 400 * u;
  const H = header + body + footer;
  const x0 = props.x * u, y0 = props.y * u;
  const marks = marksOf(props, [0.04, 0.26, 0.52, 0.72]);
  const ease = (a, b, e = Easing.inOutSine) => interpolate(frame, [a * T, b * T], [0, 1],
    { easing: e, clamp: true });
  const lit = marks.map((m) => ease(m, m + 0.05));
  const level = (i) => DIM + (1 - DIM) * lit[i];
  const step = (W - 2 * pad) / 4;
  const cx = [0, 1, 2, 3].map((i) => x0 + pad + (i + 0.5) * step);
  const cy = y0 + header + 150 * u;
  const pw = 170 * u;

  // 1: the open photo with an ember dot (unsaved changes) that pulses once lit.
  const pulse = 1 + 0.18 * Math.sin(frame / 6) * lit[0];
  const s1 = windowFrame(cx[0], cy, pw + 40 * u, pw * 0.7 + 60 * u, u,
    photo(cx[0], cy + 11 * u, pw, u) + `<circle cx="${cx[0] + (pw + 40 * u) / 2 - 16 * u}"
      cy="${cy - (pw * 0.7 + 60 * u) / 2 + 11 * u}" r="${6 * u * pulse}" fill="${EMBER}"/>`, level(0));

  // 2: the recovery folder; a copy drops in while the 30 s arc fills.
  const drop = ease(marks[1] + 0.03, marks[1] + 0.14, Easing.inOutCubic);
  const arc = ease(marks[1], marks[1] + 0.12);
  const fx = cx[1], fy = cy + 52 * u, fw = 190 * u, fh = 96 * u;
  const r = 30 * u, ax = cx[1] + 78 * u, ay = cy - 92 * u, sweep = 2 * Math.PI * Math.min(arc, 0.9999);
  const arcPath = `M ${ax} ${ay - r} A ${r} ${r} 0 ${sweep > Math.PI ? 1 : 0} 1
    ${ax + r * Math.sin(sweep)} ${ay - r * Math.cos(sweep)}`;
  const s2 = `<g opacity="${level(1)}">
    ${photo(cx[1] - 20 * u, cy - 70 * u + drop * 104 * u, 110 * u, u, 0.35 + 0.65 * lit[1])}
    <path d="M ${fx - fw / 2} ${fy - fh / 2 + 14 * u} L ${fx - fw / 2} ${fy + fh / 2} L ${fx + fw / 2} ${fy + fh / 2}
      L ${fx + fw / 2} ${fy - fh / 2 + 14 * u}" fill="none" stroke="${PAPER}" stroke-width="${2.5 * u}"
      stroke-linejoin="round" stroke-opacity="0.8"/>
    <rect x="${fx - fw / 2}" y="${fy - 4 * u}" width="${fw}" height="${fh / 2 + 4 * u}" fill="#1B2621"
      stroke="${PAPER}" stroke-opacity="0.8" stroke-width="${2.5 * u}"/>
    ${mono(fx, fy + fh / 2 - 14 * u, "RECOVERY", 15 * u, PAPER, 0.75)}
    <circle cx="${ax}" cy="${ay}" r="${r}" fill="none" stroke="${PAPER}" stroke-opacity="0.2" stroke-width="${5 * u}"/>
    ${arc > 0 ? `<path d="${arcPath}" fill="none" stroke="${BRASS}" stroke-width="${5 * u}" stroke-linecap="round"/>` : ""}
    ${mono(ax, ay + 6 * u, "30 S", 14 * u, BRASS, 0.9)}
  </g>`;

  // 3: the window goes (a cross over it, then it fades); the folder's copy stays.
  const cross = ease(marks[2] + 0.01, marks[2] + 0.06, Easing.outCubic);
  const gone = ease(marks[2] + 0.08, marks[2] + 0.16);
  const ww = pw + 40 * u, wh = pw * 0.7 + 60 * u, c = 46 * u;
  const s3 = `<g opacity="${level(2)}">
    ${windowFrame(cx[2], cy - 20 * u, ww, wh, u, photo(cx[2], cy - 9 * u, pw, u), 1 - 0.75 * gone)}
    <g stroke="${EMBER}" stroke-width="${9 * u}" stroke-linecap="round" opacity="${cross}">
      <path d="M ${cx[2] - c} ${cy - 20 * u - c} L ${cx[2] + c} ${cy - 20 * u + c}"/>
      <path d="M ${cx[2] + c} ${cy - 20 * u - c} L ${cx[2] - c} ${cy - 20 * u + c}"/>
    </g>
  </g>`;

  // 4: the Recover Unsaved Work window; its row is chosen, Recover Copy lights, and the
  // recovered photo comes out beside it.
  const row = ease(marks[3] + 0.03, marks[3] + 0.07);
  const press = ease(marks[3] + 0.09, marks[3] + 0.12);
  const out = ease(marks[3] + 0.12, marks[3] + 0.2, Easing.outCubic);
  const kw = 220 * u, kh = 150 * u, kx = cx[3] - kw / 2, ky = cy - kh / 2 - 26 * u;
  const panel = `
    <rect x="${kx + 10 * u}" y="${ky + 30 * u}" width="${kw - 20 * u}" height="${34 * u}" rx="${4 * u}"
      fill="${TEAL}" opacity="${0.15 + 0.85 * row}"/>
    <rect x="${kx + 18 * u}" y="${ky + 39 * u}" width="${110 * u}" height="${6 * u}" rx="${3 * u}" fill="${PAPER}" opacity="0.8"/>
    <rect x="${kx + 18 * u}" y="${ky + 51 * u}" width="${70 * u}" height="${5 * u}" rx="${2.5 * u}" fill="${PAPER}" opacity="0.45"/>
    <rect x="${kx + kw - 112 * u}" y="${ky + kh - 40 * u}" width="${100 * u}" height="${28 * u}" rx="${6 * u}"
      fill="${press > 0 ? BRASS : "none"}" fill-opacity="${press}" stroke="${BRASS}" stroke-width="${1.5 * u}"/>
    ${mono(kx + kw - 62 * u, ky + kh - 21 * u, "RECOVER", 12 * u, press > 0.5 ? INK : BRASS, 1)}`;
  const s4 = `<g opacity="${level(3)}">
    ${windowFrame(cx[3], cy - 26 * u, kw, kh, u, panel)}
    <g opacity="${out}" transform="translate(${(1 - out) * -30 * u} ${out * 6 * u})">
      ${photo(cx[3] + 40 * u, cy + 86 * u, 112 * u, u, 1, true)}
      <circle cx="${cx[3] + 40 * u + 56 * u}" cy="${cy + 86 * u - 39 * u}" r="${5 * u}" fill="${EMBER}"/>
    </g>
  </g>`;

  // Arrows between the stations, drawn as the next one lights.
  let arrows = "";
  for (let i = 0; i < 3; i++) {
    const a = lit[i + 1], xa = cx[i] + step * 0.36, xb = cx[i + 1] - step * 0.36, ya = cy;
    const xe = xa + (xb - xa) * a;
    arrows += `<path d="M ${xa} ${ya} L ${xe} ${ya}" stroke="${BRASS}" stroke-width="${2.5 * u}"
      stroke-linecap="round" opacity="${0.25 + 0.6 * a}"/>
      <path d="M ${xe - 9 * u} ${ya - 8 * u} L ${xe} ${ya} L ${xe - 9 * u} ${ya + 8 * u}" fill="none"
      stroke="${BRASS}" stroke-width="${2.5 * u}" stroke-linecap="round" stroke-linejoin="round" opacity="${a}"/>`;
  }

  const labels = [["EDITS", "NOT YET SAVED"], ["A RECOVERY COPY", "ABOUT EVERY 30 S"],
                  ["AN UNEXPECTED QUIT", "THE COPY STAYS"], ["NEXT LAUNCH", "RECOVER COPY"]];
  let rows = "";
  labels.forEach(([key, text], i) => {
    const ly = y0 + header + 318 * u;
    rows += mono(cx[i], ly, key, 19 * u, BRASS, level(i)) + mono(cx[i], ly + 32 * u, text, 16 * u, PAPER, 0.85 * level(i));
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
      ${arrows}${s1}${s2}${s3}${s4}${rows}
      <text x="${x0 + pad}" y="${y0 + H - 20 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
