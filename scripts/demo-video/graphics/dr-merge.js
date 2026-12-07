// Combining photos of one scene, on dr-raw's card: a drawn night courtyard (a brick wall, a
// floodlight, a lit window, an inflatable figure and a garden) at three exposures, in one of
// three stages.
//   align — three handheld frames of it, stacked at half opacity and out of line. Matching
//           details are marked in each (the lamp, the hat), then the upper two slide onto the
//           bottom one, which stays put, and the picture comes out sharp.
//   hdr   — the three exposures down the left, two stops apart, each with the part of the
//           range it holds; the shadows come from the bright frame and the highlights from the
//           dark one, and they meet in one 32-bit picture on the right whose bar spans all three.
//   blend — two overlapping frames of a fjord, the right one brighter, with a hard seam; each
//           layer's mask is drawn under it (white shows, black hides), then the tones match and
//           the seam goes: one panorama.
// `marks` gives the clip fractions where the narration names each stage's two steps.
export const meta = { name: "Doctored merge and align", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "align", options: ["align", "hdr", "blend"] },
  title:    { type: "string", default: "AUTO-ALIGN" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  marks:    { type: "string", default: "" },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", GREEN = "#1F8564";

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function frameRect(x, y, w, h, u, stroke = PAPER, opacity = 0.35, width = 1.5) {
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${stroke}"
    stroke-opacity="${opacity}" stroke-width="${width * u}"/>`;
}

// The courtyard at `ev` stops (-2 dark … +2 bright; `hdr` true draws the merged picture: the
// lamp's detail of the dark frame and the garden of the bright one). Feature points, as
// fractions of the frame, are LAMP and HAT.
const LAMP = [0.66, 0.24], HAT = [0.3, 0.38];
function courtyard(x, y, w, h, id, ev, hdr = false) {
  const P = (fx, fy) => `${x + fx * w} ${y + fy * h}`;
  const lift = hdr ? 0.75 : Math.max(0, Math.min(1, (ev + 2) / 4));  // 0 dark … 1 bright
  const clip = hdr ? 0.05 : Math.max(0, Math.min(1, (ev + 0.5) / 2.5)); // lamp blown out
  const dark = hdr ? 0.12 : 0.62 * (1 - lift);
  let bricks = "";
  for (let r = 0; r < 9; r++) {
    const by = y + (0.05 + r * 0.06) * h;
    bricks += `<path d="M ${x} ${by} L ${x + w} ${by}" stroke="#2A140E" stroke-width="${0.004 * w}" opacity="0.6"/>`;
  }
  return `<defs>
      <radialGradient id="dr-mg-glow-${id}" cx="${LAMP[0]}" cy="${LAMP[1]}" r="${0.22 + 0.25 * clip}">
        <stop offset="0" stop-color="#FFFFFF" stop-opacity="${0.55 + 0.45 * clip}"/>
        <stop offset="${0.25 + 0.45 * clip}" stop-color="#FFF6E0" stop-opacity="${0.25 + 0.6 * clip}"/>
        <stop offset="1" stop-color="#FFF6E0" stop-opacity="0"/></radialGradient>
      <clipPath id="dr-mg-c-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath>
    </defs>
    <g clip-path="url(#dr-mg-c-${id})">
      <rect x="${x}" y="${y}" width="${w}" height="${h * 0.62}" fill="#7A3B2A"/>${bricks}
      <rect x="${x + 0.1 * w}" y="${y + 0.12 * h}" width="${0.12 * w}" height="${0.16 * h}" fill="#F3C978"/>
      <rect x="${x + 0.82 * w}" y="${y + 0.14 * h}" width="${0.1 * w}" height="${0.15 * h}" fill="#2B2F38"/>
      <rect x="${x}" y="${y + 0.62 * h}" width="${w}" height="${0.38 * h}" fill="#3F6B2E"/>
      ${[0.1, 0.45, 0.78].map((f) => `<ellipse cx="${x + f * w}" cy="${y + 0.75 * h}" rx="${0.11 * w}"
        ry="${0.08 * h}" fill="#2E5222"/>`).join("")}
      <rect x="${x + 0.24 * w}" y="${y + 0.42 * h}" width="${0.12 * w}" height="${0.36 * h}" rx="${0.05 * w}" fill="#F0A64A"/>
      <path d="M ${P(0.22, 0.44)} L ${P(0.38, 0.44)} L ${P(0.3, 0.3)} Z" fill="#D8322C"/>
      <circle cx="${x + 0.3 * w}" cy="${y + 0.3 * h}" r="${0.018 * w}" fill="#FFFFFF"/>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#000" opacity="${dark}"/>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-mg-glow-${id})"/>
      <rect x="${x + 0.63 * w}" y="${y + 0.215 * h}" width="${0.06 * w}" height="${0.05 * h}" rx="${0.008 * w}"
        fill="#FFFFFF" stroke="#6B6B6B" stroke-width="${0.006 * w * (1 - clip)}"/>
    </g>`;
}

function marker(x, y, u, opacity) {
  return `<circle cx="${x}" cy="${y}" r="${13 * u}" fill="none" stroke="${BRASS}" stroke-width="${3 * u}"
    opacity="${opacity}"/>`;
}

function alignStage(frame, ctx, u, gx, gy, w, h, marks) {
  const T = ctx.durationInFrames;
  const [mFind, mMove] = marks;
  const find = interpolate(frame, [mFind * T, mFind * T + 12], [0, 1], { clamp: true });
  const move = interpolate(frame, [mMove * T, mMove * T + 30], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const pw = w * 0.56, ph = pw * 0.62, px = gx + (w - pw) / 2, py = gy + (h - ph) / 2 + 8 * u;
  // Handheld offsets of the upper two frames, in card units, and a slight turn of the top one.
  const shifts = [[0, 0, 0], [26, -18, 0], [-30, 22, -2.2]];
  const evs = [-2, 0, 2];
  let frames = "", marks2 = "";
  shifts.forEach(([dx, dy, turn], i) => {
    const k = 1 - move;
    const ox = px + dx * u * k, oy = py + dy * u * k, a = turn * k;
    const cx = ox + pw / 2, cy = oy + ph / 2;
    frames += `<g transform="rotate(${a} ${cx} ${cy})" opacity="${i === 0 ? 1 : 0.5}">
      ${courtyard(ox, oy, pw, ph, `al${i}`, evs[i])}${frameRect(ox, oy, pw, ph, u, i === 0 ? BRASS : PAPER, 0.7)}</g>`;
    marks2 += `<g transform="rotate(${a} ${cx} ${cy})">${marker(ox + LAMP[0] * pw, oy + LAMP[1] * ph, u, find * (1 - 0.6 * move))}
      ${marker(ox + HAT[0] * pw, oy + HAT[1] * ph, u, find * (1 - 0.6 * move))}</g>`;
  });
  const labelY = py + ph + 46 * u;
  return `${frames}${marks2}
    ${mono(px, py - 22 * u, move > 0.5 ? "ALIGNED" : "THREE FRAMES, SHOT BY HAND", 19 * u, BRASS)}
    ${mono(px, labelY, "SAME DETAILS IN EACH LAYER", 17 * u, PAPER, 0.85 * find * (1 - move))}
    ${mono(px, labelY, "THE BOTTOM LAYER STAYS PUT", 17 * u, BRASS, move)}`;
}

function rangeBar(x, y, w, u, from, to, color, opacity = 1) {
  // A bar across the scene's range of light, -6 … +6 stops over `w`; this frame holds from…to.
  const s = (v) => x + ((v + 6) / 12) * w;
  return `<rect x="${x}" y="${y}" width="${w}" height="${6 * u}" rx="${3 * u}" fill="${PAPER}" opacity="0.18"/>
    <rect x="${s(from)}" y="${y}" width="${s(to) - s(from)}" height="${6 * u}" rx="${3 * u}" fill="${color}"
      opacity="${opacity}"/>`;
}

function hdrStage(frame, ctx, u, gx, gy, w, h, marks) {
  const T = ctx.durationInFrames;
  const [mParts, mMerge] = marks;
  const parts = interpolate(frame, [mParts * T, mParts * T + 12], [0, 1], { clamp: true });
  const merge = interpolate(frame, [mMerge * T, mMerge * T + 24], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const tw = w * 0.24, th = tw * 0.62, gap = (h - 3 * th) / 2 - 6 * u;
  const evs = [[-2, "−2 EV", -6, 2], [0, "0 EV", -4, 4], [2, "+2 EV", -2, 6]];
  let left = "";
  evs.forEach(([ev, name, from, to], i) => {
    const ty = gy + i * (th + gap + 9 * u);
    const lit = (i === 0 || i === 2) ? parts : 0;
    left += `${courtyard(gx, ty, tw, th, `hd${i}`, ev)}
      ${frameRect(gx, ty, tw, th, u, lit > 0.5 ? BRASS : PAPER, 0.35 + 0.6 * lit, 1.5 + 1.5 * lit)}
      ${mono(gx + tw + 18 * u, ty + 26 * u, name, 19 * u, BRASS)}
      ${rangeBar(gx + tw + 18 * u, ty + 46 * u, w * 0.2, u, from, to, GREEN)}
      ${mono(gx + tw + 18 * u, ty + 86 * u, i === 0 ? "HIGHLIGHTS" : i === 2 ? "SHADOWS" : "", 16 * u, PAPER, 0.85 * lit)}`;
  });
  const mw = w * 0.42, mh = mw * 0.62, mx = gx + w - mw, my = gy + (h - mh) / 2 - 20 * u;
  const ax0 = gx + tw + w * 0.22, ax1 = mx - 14 * u;
  const arrows = [0, 1, 2].map((i) => {
    const ty = gy + i * (th + gap + 9 * u) + th / 2;
    return `<path d="M ${ax0} ${ty} C ${ax0 + 40 * u} ${ty} ${ax1 - 50 * u} ${my + mh / 2} ${ax1} ${my + mh / 2}"
      fill="none" stroke="${PAPER}" stroke-opacity="${0.15 + 0.4 * merge}" stroke-width="${2 * u}"/>`;
  }).join("");
  return `${left}${arrows}
    <g opacity="${0.25 + 0.75 * merge}">${courtyard(mx, my, mw, mh, "hdm", 0, true)}</g>
    ${frameRect(mx, my, mw, mh, u, BRASS, 0.3 + 0.6 * merge, 2)}
    ${mono(mx, my - 18 * u, "ONE 32-BIT DOCUMENT", 19 * u, BRASS)}
    ${rangeBar(mx, my + mh + 26 * u, mw, u, -6, 6, BRASS, merge)}
    ${mono(mx, my + mh + 66 * u, "THE WHOLE RANGE", 16 * u, PAPER, 0.85 * merge)}`;
}

// A drawn fjord across the panorama's full width: sky, two dark slopes and the water between.
function fjord(x, y, w, h, id, gain = 1) {
  const P = (fx, fy) => `${x + fx * w} ${y + fy * h}`;
  return `<defs><clipPath id="dr-mg-f-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath></defs>
    <g clip-path="url(#dr-mg-f-${id})">
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#7DB4E6"/>
      <ellipse cx="${x + 0.3 * w}" cy="${y + 0.16 * h}" rx="${0.2 * w}" ry="${0.07 * h}" fill="#F4F6F8" opacity="0.85"/>
      <ellipse cx="${x + 0.72 * w}" cy="${y + 0.12 * h}" rx="${0.16 * w}" ry="${0.05 * h}" fill="#F4F6F8" opacity="0.8"/>
      <path d="M ${P(0, 0.42)} L ${P(0.25, 0.36)} L ${P(0.48, 0.5)} L ${P(0.3, 1)} L ${P(0, 1)} Z" fill="#5B6E7E"/>
      <path d="M ${P(1, 0.38)} L ${P(0.7, 0.4)} L ${P(0.52, 0.52)} L ${P(0.62, 1)} L ${P(1, 1)} Z" fill="#4A6072"/>
      <path d="M ${P(0.48, 0.5)} L ${P(0.52, 0.52)} L ${P(0.62, 1)} L ${P(0.3, 1)} Z" fill="#1E5FA8"/>
      <path d="M ${P(0, 0.78)} L ${P(0.2, 0.7)} L ${P(0.32, 0.86)} L ${P(0.28, 1)} L ${P(0, 1)} Z" fill="#C9C4B8"/>
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#FFFFFF" opacity="${Math.max(0, gain - 1)}"/>
    </g>`;
}

function blendStage(frame, ctx, u, gx, gy, w, h, marks) {
  const T = ctx.durationInFrames;
  const [mMask, mPano] = marks;
  const mask = interpolate(frame, [mMask * T, mMask * T + 14], [0, 1], { clamp: true });
  const pano = interpolate(frame, [mPano * T, mPano * T + 24], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const fw = w * 0.86, fh = fw * 0.34, fx = gx + (w - fw) / 2, fy = gy + 30 * u;
  const lw = fw * 0.6, rx = fx + fw - lw, seam = fx + fw * 0.5;
  // The panorama drawn once, its right frame's part brighter until the tones match.
  const right = `<defs><clipPath id="dr-mg-r"><rect x="${seam}" y="${fy}" width="${fx + fw - seam}" height="${fh}"/></clipPath></defs>
    <g clip-path="url(#dr-mg-r)">${fjord(fx, fy, fw, fh, "r", 1.22 - 0.22 * pano)}</g>`;
  // Each layer's mask on a row of its own under the picture, at its frame's place: white where
  // the layer shows (its side of the seam), black where it is hidden.
  const masks = (x, row, label) => {
    const mh = fh * 0.2, my = fy + fh + 40 * u + row * (mh + 46 * u);
    const shows = row === 0 ? [x, seam - x] : [seam, x + lw - seam];
    return `<g opacity="${mask}">
      <rect x="${x}" y="${my}" width="${lw}" height="${mh}" fill="#000"/>
      <rect x="${shows[0]}" y="${my}" width="${shows[1]}" height="${mh}" fill="#FFFFFF"/>
      ${frameRect(x, my, lw, mh, u, PAPER, 0.5)}
      ${mono(row === 0 ? x : x + lw, my + mh + 26 * u, label, 15 * u, PAPER, 0.8, row === 0 ? "start" : "end")}</g>`;
  };
  return `${fjord(fx, fy, fw, fh, "l")}${right}
    <path d="M ${seam} ${fy} L ${seam} ${fy + fh}" stroke="${BRASS}" stroke-width="${2.5 * u}" opacity="${0.9 * (1 - pano)}"/>
    ${frameRect(fx, fy, lw, fh, u, PAPER, 0.6 * (1 - pano))}${frameRect(rx, fy + 6 * u, lw, fh - 6 * u, u, PAPER, 0.6 * (1 - pano))}
    ${mono(fx, fy - 14 * u, pano > 0.5 ? "ONE PANORAMA" : "TWO FRAMES  ·  ONE SEAM", 19 * u, BRASS)}
    ${masks(fx, 0, "LEFT LAYER'S MASK")}${masks(rx, 1, "RIGHT LAYER'S MASK")}`;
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
  const stage = props.stage === "hdr" ? hdrStage : props.stage === "blend" ? blendStage : alignStage;
  const fallback = props.stage === "hdr" ? [0.3, 0.6] : props.stage === "blend" ? [0.3, 0.65] : [0.3, 0.6];
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frame, ctx, u, gx, gy, w, h, marksOf(props, fallback))}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
